#!/usr/bin/env python3
"""Generate a macOS Finder .DS_Store for a styled drag-to-install DMG.

Uses only the Python 3 standard library (no Finder AppleScript, no third-party
packages, immune to `DSDontWriteUSBStores`, and deterministic in headless CI).
"""

import os
import plistlib
import struct
import subprocess
import sys

MAC_EPOCH_OFFSET = 2082844800  # seconds between 1904-01-01 and 1970-01-01


def pack_pascal(text: str, total_size: int) -> bytes:
    raw = text.encode("utf-8")[: total_size - 1]
    return bytes([len(raw)]) + raw + b"\x00" * (total_size - 1 - len(raw))


def pack_tlv(tag: int, data: bytes) -> bytes:
    pad = b"\x00" if len(data) % 2 == 1 else b""
    return struct.pack(">hH", tag, len(data)) + data + pad


def pack_utf16_tlv(tag: int, text: str) -> bytes:
    encoded = text.encode("utf-16-be")
    return pack_tlv(tag, struct.pack(">H", len(encoded) // 2) + encoded)


def build_alias_v2(mount_dir: str, vol_name: str, rel_dir: str, filename: str) -> bytes:
    """Build a macOS Alias Manager v2 record for a file inside an HFS+ volume."""
    dir_path = os.path.join(mount_dir, rel_dir)
    file_path = os.path.join(dir_path, filename)

    vol_st = os.stat(mount_dir)
    dir_st = os.stat(dir_path)
    file_st = os.stat(file_path)

    vol_cdate = int(getattr(vol_st, "st_birthtime", vol_st.st_ctime)) + MAC_EPOCH_OFFSET
    file_cdate = int(getattr(file_st, "st_birthtime", file_st.st_ctime)) + MAC_EPOCH_OFFSET

    # Fixed 150-byte Alias v2 header (size field filled in after appending TLV tags).
    header_body = (
        struct.pack(">HH", 2, 0)  # version=2, kind=0 (file)
        + pack_pascal(vol_name, 28)
        + struct.pack(">I", vol_cdate & 0xFFFFFFFF)
        + b"H+"  # HFS+ signature
        + struct.pack(">H", 5)  # volume type: ejectable / disk image
        + struct.pack(">I", dir_st.st_ino & 0xFFFFFFFF)
        + pack_pascal(filename, 64)
        + struct.pack(">I", file_st.st_ino & 0xFFFFFFFF)
        + struct.pack(">I", file_cdate & 0xFFFFFFFF)
        + b"\x00\x00\x00\x00"  # file type
        + b"\x00\x00\x00\x00"  # file creator
        + struct.pack(">hh", -1, -1)  # nlvl_from, nlvl_to
        + struct.pack(">IH", 0x00000D02, 0)  # vol_attrs, vol_fsid
        + b"\x00" * 10
    )

    rel_posix = f"{rel_dir}/{filename}"
    carbon_path = f"{vol_name}:{rel_dir}:{filename}"

    tags = b"".join(
        [
            pack_tlv(0, rel_dir.encode("utf-8")),
            pack_tlv(1, struct.pack(">I", dir_st.st_ino & 0xFFFFFFFF)),
            pack_tlv(2, carbon_path.encode("utf-8")),
            pack_utf16_tlv(14, filename),
            pack_utf16_tlv(15, vol_name),
            pack_tlv(18, rel_posix.encode("utf-8")),
            pack_tlv(19, f"/Volumes/{vol_name}".encode("utf-8")),
            struct.pack(">hH", -1, 0),  # end-of-tags marker
        ]
    )

    total_len = 6 + len(header_body) + len(tags)
    return struct.pack(">IH", 0, total_len) + header_body + tags


def build_native_bookmark(file_path: str) -> bytes:
    """Create an official macOS NSURL bookmark blob for `backgroundImageBookmark`."""
    swift_src = (
        "import Foundation\n"
        "let url = URL(fileURLWithPath: CommandLine.arguments[1])\n"
        "let data = try url.bookmarkData(options: [.minimalBookmark], includingResourceValuesForKeys: nil, relativeTo: nil)\n"
        "FileHandle.standardOutput.write(data)\n"
    )
    res = subprocess.run(["swift", "-", file_path], input=swift_src.encode("utf-8"), capture_output=True, check=True)
    return res.stdout


def encode_record(filename: str, code: bytes, dtype: bytes, payload: bytes) -> bytes:
    name_utf16 = filename.encode("utf-16-be")
    body = struct.pack(">I", len(payload)) + payload if dtype == b"blob" else payload
    return struct.pack(">I", len(name_utf16) // 2) + name_utf16 + code + dtype + body


def pack_iloc(x: int, y: int) -> bytes:
    return struct.pack(">IIHHII", x, y, 0xFFFF, 0xFFFF, 0xFFFF0000, 0)[:16]


def build_dsstore(records: list[tuple[str, bytes, bytes, bytes]]) -> bytes:
    """Pack DS_Store records into an Apple Buddy-allocator + single-leaf B-tree file."""
    # Finder requires records sorted by case-folded filename, then 4-char structure ID.
    sorted_records = sorted(records, key=lambda r: (r[0].lower(), r[1]))
    leaf_body = struct.pack(">II", 0, len(sorted_records)) + b"".join(
        encode_record(name, code, dtype, payload) for name, code, dtype, payload in sorted_records
    )

    # Pick a power-of-2 leaf block size (>= 4096) that holds all records.
    leaf_log2 = 12
    while (1 << leaf_log2) < len(leaf_body):
        leaf_log2 += 1
    leaf_size = 1 << leaf_log2

    # Layout in allocator space (file_offset = alloc_offset + 4):
    #   0x0000..0x0020 (32 B)      : Bud1 header
    #   0x0020..0x0040 (32 B)      : Block 1 = DSDB superblock
    #   0x0040..0x0800 (free)      : Buddy free blocks (64, 128, 256, 512, 1024)
    #   0x0800..0x1000 (2048 B)    : Block 0 = Allocator root block
    #   leaf_off..leaf_off+size    : Block 2 = B-tree leaf node
    root_off, root_log2, root_size = 0x0800, 11, 2048
    dsdb_off, dsdb_log2 = 0x0020, 5
    leaf_off = max(0x1000, leaf_size)
    total_alloc = leaf_off + leaf_size

    buf = bytearray(4 + total_alloc)

    # 36-byte file header
    struct.pack_into(">I4sIII", buf, 0, 1, b"Bud1", root_off, root_size, root_off)

    # Block 1: DSDB superblock
    struct.pack_into(">IIIII", buf, 4 + dsdb_off, 2, 0, len(sorted_records), 1, leaf_size)

    # Block 2: B-tree leaf node
    buf[4 + leaf_off : 4 + leaf_off + len(leaf_body)] = leaf_body

    # Block 0: Allocator root block
    block_addrs = [
        root_off | root_log2,
        dsdb_off | dsdb_log2,
        leaf_off | leaf_log2,
    ]
    offsets_table = block_addrs + [0] * (256 - len(block_addrs))

    # Free buddy blocks covering unused power-of-2 ranges in [0x0040, leaf_off)
    free_lists: list[list[int]] = [[] for _ in range(32)]
    for bit in range(6, 11):  # 0x0040, 0x0080, 0x0100, 0x0200, 0x0400
        free_lists[bit].append(1 << bit)
    pos = 0x1000
    while pos < leaf_off:
        free_lists[12].append(pos)
        pos += 0x1000

    root_parts = [
        struct.pack(">II", len(block_addrs), 0),
        struct.pack(">256I", *offsets_table),
        struct.pack(">I", 1),  # 1 TOC entry ("DSDB" -> block 1)
        bytes([4]) + b"DSDB" + struct.pack(">I", 1),
    ]
    for flist in free_lists:
        root_parts.append(struct.pack(">I", len(flist)))
        if flist:
            root_parts.append(struct.pack(f">{len(flist)}I", *flist))

    root_data = b"".join(root_parts)
    assert len(root_data) <= root_size
    buf[4 + root_off : 4 + root_off + len(root_data)] = root_data
    return bytes(buf)


def main() -> None:
    if len(sys.argv) not in (3, 4):
        sys.exit(f"Usage: {sys.argv[0]} <mount_dir> <app_name> [volume_name]")

    mount_dir = sys.argv[1]
    app_name = sys.argv[2]
    vol_name = sys.argv[3] if len(sys.argv) == 4 else os.path.basename(mount_dir.rstrip("/"))
    bg_path = os.path.join(mount_dir, ".background", "background.tiff")

    alias_bytes = build_alias_v2(mount_dir, vol_name, ".background", "background.tiff")
    bookmark_bytes = build_native_bookmark(bg_path)

    bwsp = plistlib.dumps(
        {
            "ContainerShowSidebar": False,
            "ShowPathbar": False,
            "ShowSidebar": False,
            "ShowStatusBar": False,
            "ShowTabView": False,
            "ShowToolbar": False,
            # Cocoa bottom-left origin; height = 420pt content + 28pt Finder titlebar.
            "WindowBounds": "{{240, 320}, {660, 448}}",
        },
        fmt=plistlib.FMT_BINARY,
    )

    icvp = plistlib.dumps(
        {
            "arrangeBy": "none",
            "backgroundColorBlue": 0.902,
            "backgroundColorGreen": 0.937,
            "backgroundColorRed": 0.961,
            "backgroundImageAlias": alias_bytes,
            "backgroundImageBookmark": bookmark_bytes,
            "backgroundType": 2,
            "gridOffsetX": 0.0,
            "gridOffsetY": 0.0,
            "gridSpacing": 100.0,
            "iconSize": 116.0,
            "labelOnBottom": True,
            "showIconPreview": True,
            "showItemInfo": False,
            "textSize": 13.0,
            "viewOptionsVersion": 1,
        },
        fmt=plistlib.FMT_BINARY,
    )

    records = [
        (".", b"vSrn", b"long", struct.pack(">I", 1)),
        (".", b"bwsp", b"blob", bwsp),
        (".", b"icvp", b"blob", icvp),
        (app_name, b"Iloc", b"blob", pack_iloc(180, 194)),
        ("Applications", b"Iloc", b"blob", pack_iloc(480, 194)),
        (".background", b"Iloc", b"blob", pack_iloc(180, 560)),
        (".VolumeIcon.icns", b"Iloc", b"blob", pack_iloc(480, 560)),
    ]

    dsstore_path = os.path.join(mount_dir, ".DS_Store")
    with open(dsstore_path, "wb") as f:
        f.write(build_dsstore(records))


if __name__ == "__main__":
    main()
