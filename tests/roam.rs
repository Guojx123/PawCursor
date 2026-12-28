use cat_cursor::cat::{Cat, Input};
use glam::{Vec2, vec2};

const DT: f32 = 1.0 / 60.0;

fn bounds() -> (Vec2, Vec2) {
    (vec2(0.0, 0.0), vec2(800.0, 600.0))
}

#[test]
fn roam_mode_wanders_by_itself_and_ignores_the_pointer() {
    let mut cat = Cat::new(vec2(300.0, 300.0));
    cat.set_bounds(bounds().0, bounds().1);
    cat.set_roam(true);
    assert!(cat.is_roaming());

    // The pointer sits in a corner and keeps clicking and scrolling there.
    let pointer = vec2(790.0, 10.0);
    let mut prev = cat.screen();
    let mut travelled = 0.0;
    let mut closest = f32::MAX;
    let mut stops = 0;
    let mut was_moving = false;
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for i in 0..60 * 120 {
        let mut input = Input::at(pointer);
        input.buttons[0] = i % 17 == 0;
        input.scroll = if i % 23 == 0 { 25.0 } else { 0.0 };
        cat.update(DT, input);

        let now = cat.screen();
        travelled += now.distance(prev);
        prev = now;
        closest = closest.min(now.distance(pointer));
        if i >= 1 {
            (min_x, max_x) = (min_x.min(now.x), max_x.max(now.x));
            (min_y, max_y) = (min_y.min(now.y), max_y.max(now.y));
        }

        let moving = cat.speed > 5.0;
        if was_moving && !moving {
            stops += 1;
        }
        was_moving = moving;

        // Clicks and scrolls elsewhere must not make the roaming pet swat or roll.
        assert!(cat.impact < 0.01, "click was reacted to at frame {i}: impact {}", cat.impact);
        assert!(cat.ball < 0.01, "scroll was reacted to at frame {i}: ball {}", cat.ball);
        assert!(!cat.is_carried(), "clicks far from the pet must not pick it up");
    }

    assert!(travelled > 400.0, "roaming pet should explore the desktop, moved only {travelled:.0}");
    assert!(stops >= 2, "roaming pet should stroll and settle repeatedly, stopped {stops} times");
    assert!(closest > 90.0, "roaming pet must not chase the pointer, came within {closest:.0}");
    // Stays inside the desktop away from the screen edges.
    assert!(min_x >= 70.0 && max_x <= 730.0, "x range [{min_x:.0}, {max_x:.0}]");
    assert!(min_y >= 70.0 && max_y <= 598.0, "y range [{min_y:.0}, {max_y:.0}]");
    assert!(max_x - min_x > 120.0 && max_y - min_y > 120.0, "should cover the desktop, not pace in place");
}

#[test]
fn leaving_roam_returns_to_following_the_pointer() {
    let mut cat = Cat::new(Vec2::ZERO);
    cat.set_bounds(bounds().0, bounds().1);
    cat.set_roam(true);
    for _ in 0..60 * 20 {
        cat.update(DT, Input::at(vec2(790.0, 10.0)));
    }
    let away = cat.screen();
    cat.set_roam(false);
    assert!(!cat.is_roaming());

    let pointer = vec2(300.0, 200.0);
    for _ in 0..60 * 3 {
        cat.update(DT, Input::at(pointer));
    }
    let gap = cat.screen().distance(pointer);
    assert!(gap < 44.0, "after leaving roam the pet should stand by the pointer: gap {gap:.1}, from {away:?}");
    // And it reacts to pointer clicks again.
    let mut clicked = false;
    for i in 0..40 {
        let mut input = Input::at(pointer);
        input.buttons[0] = i == 0;
        let before = cat.impact;
        cat.update(DT, input);
        clicked |= before < 0.5 && cat.impact > 0.5;
    }
    assert!(clicked, "leaving roam should restore pointer click reactions");
}

#[test]
fn a_roaming_pet_can_be_picked_up_and_carried_with_the_mouse() {
    let mut cat = Cat::new(vec2(300.0, 300.0));
    cat.set_bounds(bounds().0, bounds().1);
    cat.set_roam(true);
    let far = vec2(790.0, 10.0);
    for _ in 0..60 {
        cat.update(DT, Input::at(far));
    }
    let start = cat.screen();
    let before_pose = cat.pose;

    // Press on the body (slightly above the ground origin) to pick the pet up.
    let grab = start + vec2(0.0, -16.0);
    let held = Input { pointer: grab, buttons: [true, false, false], ..Default::default() };
    cat.update(DT, held);
    assert!(cat.is_carried(), "left press on the body should pick the pet up");
    for _ in 0..60 {
        cat.update(DT, held);
    }
    assert!(cat.lift > 0.9, "lift pose should blend in, lift={}", cat.lift);
    assert!(
        cat.pose.shadow_scale < before_pose.shadow_scale * 0.85,
        "lifted shadow should shrink: {} -> {}",
        before_pose.shadow_scale,
        cat.pose.shadow_scale
    );
    assert!(
        cat.pose.pelvis.y > before_pose.pelvis.y + 8.0,
        "body should hang above the desk: {} -> {}",
        before_pose.pelvis.y,
        cat.pose.pelvis.y
    );

    // Drag to a new spot: the pet follows the pointer with its grab offset.
    let target = vec2(520.0, 330.0);
    let drag_pointer = target + vec2(0.0, -16.0);
    let dragged = Input { pointer: drag_pointer, buttons: [true, false, false], ..Default::default() };
    for _ in 0..60 {
        cat.update(DT, dragged);
    }
    let dragged_to = cat.screen();
    assert!(dragged_to.distance(target) < 16.0, "should follow the drag to {target:?}, at {dragged_to:?}");

    // Release: put down at the drop spot and settle there.
    for _ in 0..20 {
        cat.update(DT, Input::at(drag_pointer));
    }
    assert!(!cat.is_carried(), "releasing the button should put the pet down");
    assert!(cat.lift < 0.1, "lift pose should fade out after landing, lift={}", cat.lift);
    let dropped_at = cat.screen();
    assert!(dropped_at.distance(target) < 20.0, "should land where dropped: {dropped_at:?}");

    // After a short rest it resumes exploring from the dropped spot.
    for _ in 0..60 * 12 {
        cat.update(DT, Input::at(far));
    }
    assert!(cat.screen().distance(dropped_at) > 20.0, "should resume wandering after being put down");
}

#[test]
fn leaving_roam_dashes_back_instead_of_teleporting() {
    let mut cat = Cat::new(vec2(300.0, 300.0));
    cat.set_bounds(bounds().0, bounds().1);
    cat.set_roam(true);
    for _ in 0..60 * 8 {
        cat.update(DT, Input::at(vec2(790.0, 10.0)));
    }
    // Put the pointer far across the desktop from wherever the pet wandered to.
    let here = cat.screen();
    let pointer = if here.x > 400.0 { vec2(20.0, 560.0) } else { vec2(780.0, 20.0) };
    cat.update(DT, Input::at(pointer));
    let gap = cat.screen().distance(pointer);
    assert!(gap > 200.0, "test needs a distant pointer, gap {gap:.1}");

    cat.set_roam(false);
    let before = cat.screen();
    cat.update(DT, Input::at(pointer));
    let jump = before.distance(cat.screen());
    assert!(jump < gap * 0.25, "leaving roam must not teleport: jumped {jump:.1} of a {gap:.1} gap in one frame");

    for _ in 0..120 {
        cat.update(DT, Input::at(pointer));
    }
    let gap = cat.screen().distance(pointer);
    assert!(gap < 44.0, "after leaving roam the pet should reach the pointer, gap {gap:.1}");
}

#[test]
fn entering_roam_wakes_a_pet_from_its_bed_and_sends_it_out() {
    let mut cat = Cat::new(Vec2::ZERO);
    cat.set_bounds(bounds().0, bounds().1);
    cat.go_to_nest(vec2(600.0, 450.0));
    for _ in 0..60 * 8 {
        cat.update(DT, Input::at(Vec2::ZERO));
    }
    assert!(cat.is_settled_in_nest());

    cat.set_roam(true);
    let start = cat.screen();
    let mut travelled = 0.0;
    let mut prev = start;
    for _ in 0..60 * 8 {
        cat.update(DT, Input::at(Vec2::ZERO));
        let now = cat.screen();
        travelled += now.distance(prev);
        prev = now;
    }
    assert!(!cat.is_resting_in_nest(), "desktop play should leave the cat bed");
    assert!(travelled > 120.0, "woken roaming pet should start exploring, moved {travelled:.0} from {start:?}");
}

#[test]
fn a_roaming_pet_plays_with_its_yarn_on_its_own() {
    let mut cat = Cat::new(Vec2::ZERO);
    cat.set_bounds(bounds().0, bounds().1);
    cat.yarn_enabled = true;
    cat.set_roam(true);
    let pointer = vec2(790.0, 10.0);
    let mut chases = 0;
    let mut batted = false;
    let mut was_chasing = false;
    for _ in 0..60 * 60 {
        cat.update(DT, Input::at(pointer));
        let yarn = cat.yarn.expect("yarn enabled");
        if yarn.chasing && !was_chasing {
            chases += 1;
        }
        was_chasing = yarn.chasing;
        batted |= cat.impact > 0.5;
    }
    assert!(chases >= 1, "roaming pet should trot after its ball by itself");
    assert!(batted, "roaming pet should bat the ball around");
}

#[test]
fn a_hidden_roaming_pet_resumes_its_stroll_in_place() {
    let mut cat = Cat::new(vec2(300.0, 300.0));
    cat.set_bounds(bounds().0, bounds().1);
    cat.set_roam(true);
    let pointer = vec2(790.0, 10.0);
    for _ in 0..60 * 2 {
        cat.update(DT, Input::at(pointer));
    }
    // While hidden the app stops stepping the pet entirely, so its state is
    // frozen where it was. When shown again it continues from that exact spot.
    let paused_at = cat.screen();
    let mut prev = paused_at;
    let mut moved = 0.0;
    for _ in 0..60 {
        cat.update(DT, Input::at(pointer));
        let now = cat.screen();
        assert!(now.distance(prev) < 12.0, "showing again must not teleport: {now:?} from {prev:?}");
        moved += now.distance(prev);
        prev = now;
    }
    assert!(moved > 10.0, "the stroll should pick up where it paused, moved only {moved:.1}");
}

#[test]
fn roam_mode_respects_nest_commands_and_wakes_back_into_roaming() {
    let mut cat = Cat::new(Vec2::ZERO);
    cat.set_bounds(bounds().0, bounds().1);
    cat.set_roam(true);
    for _ in 0..60 * 3 {
        cat.update(DT, Input::at(vec2(790.0, 10.0)));
    }
    cat.go_to_nest(vec2(650.0, 420.0));
    for _ in 0..60 * 8 {
        cat.update(DT, Input::at(vec2(790.0, 10.0)));
    }
    assert!(cat.is_settled_in_nest(), "roaming pet should still go to its bed when asked");
    cat.wake_from_nest();
    let mut travelled = 0.0;
    let mut prev = cat.screen();
    for _ in 0..60 * 8 {
        cat.update(DT, Input::at(vec2(790.0, 10.0)));
        let now = cat.screen();
        travelled += now.distance(prev);
        prev = now;
    }
    assert!(!cat.is_resting_in_nest());
    assert!(travelled > 120.0, "waking a roaming pet should resume exploring, moved {travelled:.0}");
}
