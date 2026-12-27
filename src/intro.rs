//! Startup intro animation (Plan A — "探头漫步"):
//! 1. Giant close-up peek over the bottom edge of the display with a curious blink.
//! 2. Elastic hop onto the desktop with a soft landing ripple ring.
//! 3. Back-facing perspective depth walk into the center of the screen, shrinking
//!    smoothly from ~3.8x to 1.0x while leaving fading perspective paw prints.
//! 4. Look-back greeting ("MEOW!" + sparkles + paw wave) and smooth trot to the pointer.

use cat_cursor::{
    cat::{IntroPose, REACH, wrap},
    figure::{HALF_SIZE, IntroPawPrint, IntroTrail},
};
use glam::{DVec2, Vec2, dvec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const PEEK_END: f32 = 0.52;
const HOP_END: f32 = 0.84;
const WALK_END: f32 = 1.94;
const GREET_END: f32 = 2.26;
const SPRINT_MIN: f32 = 0.18;
const SPRINT_MAX: f32 = 0.36;
const SPRINT_SPEED: f64 = 1750.0;

/// Brief grace window so a double-click that launched the app does not immediately cancel the intro.
const INTERRUPT_GRACE: f32 = 0.35;

/// Nominal peak scale relative to the user's configured pet size.
const PEAK_SCALE: f64 = 3.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntroCue {
    Land,
    Meow,
}

#[derive(Clone, Debug)]
pub struct IntroFrame {
    pub screen_at: DVec2,
    pub stage_unit: f64,
    pub draw_unit: f64,
    pub pose: IntroPose,
    pub trail: Option<IntroTrail>,
    pub trail_center: DVec2,
    pub trail_unit: f64,
    pub cue: Option<IntroCue>,
    pub done: bool,
}

pub struct Intro {
    elapsed: f32,
    first_frame: bool,
    disp_origin: DVec2,
    disp_size: DVec2,
    disp_scale: f64,
    base_unit: f64,
    peak_scale: f64,
    trail_center: DVec2,
    trail_unit: f64,
    sprint_duration: Option<f32>,
    land_cue_fired: bool,
    meow_cue_fired: bool,
}

impl Intro {
    pub fn new(
        disp_origin: DVec2,
        disp_size: DVec2,
        disp_scale: f64,
        base_unit: f64,
        pixels: f64,
        nest_half: f32,
    ) -> Self {
        let pixels = pixels.max(1.0);
        let base_unit = base_unit.max(0.1);
        let max_by_display = (disp_size.x.min(disp_size.y) * 0.72) / (f64::from(HALF_SIZE) * 2.0 * base_unit);
        let max_by_gpu = (2048.0 / pixels) / (f64::from(HALF_SIZE) * 2.0 * base_unit);
        let peak_scale = PEAK_SCALE.min(max_by_display).min(max_by_gpu).max(1.35);

        let cx = disp_origin.x + disp_size.x * 0.5;
        let trail_center = dvec2(cx, disp_origin.y + disp_size.y * 0.69);
        let trail_half_desktop = (disp_size.y * 0.28).max(160.0 * disp_scale);
        let max_trail_unit = (1536.0 / pixels) / (f64::from(nest_half) * 2.0);
        let trail_unit = (trail_half_desktop / f64::from(nest_half)).min(max_trail_unit).max(0.5);

        Intro {
            elapsed: 0.0,
            first_frame: true,
            disp_origin,
            disp_size,
            disp_scale: disp_scale.max(0.5),
            base_unit,
            peak_scale,
            trail_center,
            trail_unit,
            sprint_duration: None,
            land_cue_fired: false,
            meow_cue_fired: false,
        }
    }

    pub fn can_interrupt(&self) -> bool {
        self.elapsed >= INTERRUPT_GRACE
    }

    pub fn step(&mut self, dt: f32, pointer: DVec2) -> IntroFrame {
        let dt = dt.clamp(0.0, 0.05);
        if !self.first_frame {
            self.elapsed += dt;
        }
        let snap_pose = self.first_frame;
        self.first_frame = false;

        let cx = self.disp_origin.x + self.disp_size.x * 0.5;
        let bottom = self.disp_origin.y + self.disp_size.y;
        let land_y = self.disp_origin.y + self.disp_size.y * 0.85;
        let center_y = self.disp_origin.y + self.disp_size.y * 0.50;
        let peak_unit = self.base_unit * self.peak_scale;

        let sprint_dur = if self.elapsed >= GREET_END {
            *self.sprint_duration.get_or_insert_with(|| {
                let target = pointer - dvec2(f64::from(REACH) * self.base_unit, 0.0);
                let dist = dvec2(cx, center_y).distance(target);
                ((dist / (SPRINT_SPEED * self.disp_scale)) as f32).clamp(SPRINT_MIN, SPRINT_MAX)
            })
        } else {
            SPRINT_MAX
        };
        let total_duration = GREET_END + sprint_dur;
        self.elapsed = self.elapsed.min(total_duration);
        let t = self.elapsed;

        let peek_hidden_y = bottom + 72.0 * peak_unit;
        let peek_shown_y = bottom + 14.0 * peak_unit;
        let walk_start_scale = 1.0 + (self.peak_scale - 1.0) * 0.90;

        let mut cue = None;
        let (screen_at, scale, mut pose);

        if t < PEEK_END {
            // Phase 1: Giant close-up peek over the bottom bezel with curious blink.
            let p = ease_out_back((t / 0.34).clamp(0.0, 1.0));
            scale = self.peak_scale;
            screen_at = dvec2(cx, lerp_f64(peek_hidden_y, peek_shown_y, f64::from(p)));
            let blink = if (0.26..0.40).contains(&t) { (((t - 0.26) / 0.14) * PI).sin() } else { 0.0 };
            pose = IntroPose {
                screen_pos: Vec2::ZERO,
                heading: FRAC_PI_2,
                walk: 0.0,
                run: 0.0,
                stride_hz: 0.0,
                sit: 0.72,
                hop_height: 0.0,
                squash: 1.0,
                head_roll: (t * 7.2).sin() * 0.08,
                head_pitch: -0.14,
                blink,
                paw_wave: 0.0,
                meow_time: None,
                stars: 0.0,
                snap_pose,
            };
        } else if t < HOP_END {
            // Phase 2: Elastic hop onto desktop while spinning to back-facing view.
            let p = ((t - PEEK_END) / (HOP_END - PEEK_END)).clamp(0.0, 1.0);
            if p >= 0.70 && !self.land_cue_fired {
                self.land_cue_fired = true;
                cue = Some(IntroCue::Land);
            }
            scale = lerp_f64(self.peak_scale, walk_start_scale, f64::from(ease_out_cubic(p)));
            let y = lerp_f64(peek_shown_y, land_y, f64::from(ease_out_cubic(p)));
            screen_at = dvec2(cx, y);
            let hop_height = (p * PI).sin() * 26.0;
            let squash = if p > 0.72 { lerp_f32(0.84, 1.0, (p - 0.72) / 0.28) } else { 1.0 + (p * PI).sin() * 0.12 };
            // Turn smoothly from facing viewer (+PI/2) through right side to facing away (-PI/2).
            let heading = lerp_f32(FRAC_PI_2, -FRAC_PI_2, ease_in_out_cubic(p));
            pose = IntroPose {
                screen_pos: Vec2::ZERO,
                heading,
                walk: p * 0.45,
                run: 0.0,
                stride_hz: 1.8,
                sit: (1.0 - p * 1.8).max(0.0) * 0.72,
                hop_height,
                squash,
                head_roll: 0.0,
                head_pitch: -0.05 * (1.0 - p),
                blink: 0.0,
                paw_wave: 0.0,
                meow_time: None,
                stars: 0.0,
                snap_pose: false,
            };
        } else if t < WALK_END {
            // Phase 3: Back-facing perspective depth walk along a gentle S-curve to center.
            let p = ((t - HOP_END) / (WALK_END - HOP_END)).clamp(0.0, 1.0);
            scale = lerp_f64(walk_start_scale, 1.06, f64::from(p.powf(0.74)));
            screen_at = self.walk_point(p, cx, land_y, center_y);
            let sway_slope = (p * TAU).cos() * (1.0 - p * 0.55);
            let heading = -FRAC_PI_2 + sway_slope * 0.20;
            pose = IntroPose {
                screen_pos: Vec2::ZERO,
                heading,
                walk: 1.0,
                run: 0.0,
                stride_hz: 2.65,
                sit: 0.0,
                hop_height: 0.0,
                squash: 1.0,
                head_roll: sway_slope * 0.04,
                head_pitch: 0.0,
                blink: 0.0,
                paw_wave: 0.0,
                meow_time: None,
                stars: 0.0,
                snap_pose: false,
            };
        } else if t < GREET_END {
            // Phase 4a: Pause at screen center, spin around to face the user, meow + wave + stars!
            let p = ((t - WALK_END) / (GREET_END - WALK_END)).clamp(0.0, 1.0);
            if p >= 0.12 && !self.meow_cue_fired {
                self.meow_cue_fired = true;
                cue = Some(IntroCue::Meow);
            }
            scale = lerp_f64(1.06, 1.0, f64::from(ease_out_cubic(p)));
            screen_at = dvec2(cx, center_y);
            let turn = ease_out_cubic((p / 0.42).clamp(0.0, 1.0));
            let heading = lerp_f32(-FRAC_PI_2, FRAC_PI_2, turn);
            let wave = (p * PI).sin();
            pose = IntroPose {
                screen_pos: Vec2::ZERO,
                heading,
                walk: 0.0,
                run: 0.0,
                stride_hz: 0.0,
                sit: 0.22 * wave,
                hop_height: 0.0,
                squash: 1.0 + 0.04 * wave,
                head_roll: 0.14 * wave,
                head_pitch: -0.08 * wave,
                blink: 0.0,
                paw_wave: wave * 0.88,
                meow_time: Some((t - WALK_END) * 1.45),
                stars: wave * 0.92,
                snap_pose: false,
            };
        } else {
            // Phase 4b: Brisk sprint (gallop gait) from screen center straight to the live pointer.
            let p = ((t - GREET_END) / sprint_dur).clamp(0.0, 1.0);
            let ep = ease_out_cubic(p);
            scale = 1.0;
            let target = pointer - dvec2(f64::from(REACH) * self.base_unit, 0.0);
            let center = dvec2(cx, center_y);
            let delta = target - center;
            screen_at = center.lerp(target, f64::from(ep));
            let sprint_heading = if delta.length() > 8.0 { (delta.y as f32).atan2(delta.x as f32) } else { 0.0 };
            let heading = if p < 0.78 {
                lerp_angle(FRAC_PI_2, sprint_heading, ease_out_cubic((p / 0.22).clamp(0.0, 1.0)))
            } else {
                lerp_angle(sprint_heading, 0.0, (p - 0.78) / 0.22)
            };
            let run = (1.0 - smoothstep(0.76, 1.0, p)).clamp(0.0, 1.0);
            pose = IntroPose {
                screen_pos: Vec2::ZERO,
                heading,
                walk: 0.0,
                run,
                stride_hz: 4.8,
                sit: 0.0,
                hop_height: (p * PI).sin() * 8.0 * run,
                squash: 1.0 + 0.05 * run,
                head_roll: 0.0,
                head_pitch: 0.12 * run,
                blink: 0.0,
                paw_wave: 0.0,
                meow_time: (p < 0.55).then_some((t - WALK_END) * 1.45),
                stars: (1.0 - p).max(0.0) * 0.25,
                snap_pose: false,
            };
        }

        let draw_unit = self.base_unit * scale;
        pose.screen_pos = (screen_at / self.base_unit).as_vec2();
        let trail = self.build_trail(t, cx, land_y, center_y, walk_start_scale);

        IntroFrame {
            screen_at,
            stage_unit: peak_unit,
            draw_unit,
            pose,
            trail,
            trail_center: self.trail_center,
            trail_unit: self.trail_unit,
            cue,
            done: t >= total_duration,
        }
    }

    fn walk_point(&self, p: f32, cx: f64, land_y: f64, center_y: f64) -> DVec2 {
        let ep = ease_out_cubic(p);
        let sway = f64::from((p * TAU).sin() * (1.0 - p * 0.55)) * 28.0 * self.disp_scale;
        dvec2(cx + sway, lerp_f64(land_y, center_y, f64::from(ep)))
    }

    fn to_trail_offset(&self, pt: DVec2) -> Vec2 {
        ((pt - self.trail_center) / self.trail_unit).as_vec2()
    }

    fn build_trail(&self, t: f32, cx: f64, land_y: f64, center_y: f64, walk_start_scale: f64) -> Option<IntroTrail> {
        let mut trail = IntroTrail::default();

        // Landing dust/light ripple wave right as the pet touches down in Phase 2.
        const RIPPLE_START: f32 = 0.74;
        const RIPPLE_LEN: f32 = 0.34;
        if (RIPPLE_START..RIPPLE_START + RIPPLE_LEN).contains(&t) {
            let rp = (t - RIPPLE_START) / RIPPLE_LEN;
            let radius = lerp_f32(10.0, 38.0, ease_out_cubic(rp))
                * (self.base_unit / self.trail_unit) as f32
                * (self.peak_scale as f32 * 0.55);
            let center = self.to_trail_offset(dvec2(cx, land_y + 6.0 * self.disp_scale));
            trail.ripple = Some((center, radius, 1.0 - rp));
        }

        // Five alternating perspective paw prints left behind during Phase 3.
        const STEPS: [f32; 5] = [0.08, 0.26, 0.44, 0.62, 0.80];
        const PRINT_LIFE: f32 = 0.78;
        let walk_dur = WALK_END - HOP_END;
        for (idx, &step_p) in STEPS.iter().enumerate() {
            let step_time = HOP_END + step_p * walk_dur;
            if t < step_time || t >= step_time + PRINT_LIFE {
                continue;
            }
            let age = (t - step_time) / PRINT_LIFE;
            let step_scale = lerp_f64(walk_start_scale, 1.06, f64::from(step_p.powf(0.74)));
            let side = if idx % 2 == 0 { -1.0 } else { 1.0 };
            let foot_desktop = self.walk_point(step_p, cx, land_y, center_y)
                + dvec2(side * 11.5 * self.base_unit * step_scale, 5.0 * self.base_unit * step_scale);
            let print_scale = ((self.base_unit * step_scale) / self.trail_unit) as f32 * 0.82;
            let alpha = (1.0 - age).powf(1.3) * 0.82;
            trail.prints.push(IntroPawPrint { offset: self.to_trail_offset(foot_desktop), scale: print_scale, alpha });
        }

        (!trail.prints.is_empty() || trail.ripple.is_some()).then_some(trail)
    }
}

fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_f64(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    wrap(a + wrap(b - a) * t)
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    const C1: f32 = 1.70158;
    const C3: f32 = C1 + 1.0;
    1.0 + C3 * (t - 1.0).powi(3) + C1 * (t - 1.0).powi(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_a_intro_peeks_hops_shrinks_into_depth_and_reaches_pointer() {
        let mut intro = Intro::new(dvec2(0.0, 0.0), dvec2(1512.0, 982.0), 1.0, 0.9, 2.0, 72.0);
        let pointer = dvec2(960.0, 420.0);

        let mut land_cues = 0;
        let mut meow_cues = 0;
        let mut saw_ripple = false;
        let mut max_prints = 0usize;
        let mut walk_scales = Vec::new();
        let mut stage_unit: Option<f64> = None;

        let mut last = intro.step(0.0, pointer);
        assert!(last.pose.snap_pose);
        assert!(last.draw_unit > 0.9 * 3.0, "intro should start large");
        assert!(!intro.can_interrupt());

        let pet = cat_cursor::pet::Pet::built_in("black").expect("built-in black cat");
        let mut cat = cat_cursor::cat::Cat::new(Vec2::ZERO);
        cat.set_manner(pet.manner.clone());

        for _ in 0..200 {
            last = intro.step(1.0 / 60.0, pointer);
            cat.step_intro(1.0 / 60.0, last.pose);
            let fig = pet.figure(&cat);
            assert!(!fig.overflowed, "intro pet figure must not overflow GPU buffers");
            if let Some(prev) = stage_unit {
                assert!(
                    (last.stage_unit - prev).abs() < 1e-6,
                    "stage_unit must stay constant to avoid swapchain resize"
                );
            }
            stage_unit = Some(last.stage_unit);
            match last.cue {
                Some(IntroCue::Land) => land_cues += 1,
                Some(IntroCue::Meow) => meow_cues += 1,
                None => {}
            }
            if let Some(trail) = &last.trail {
                let trail_fig = cat_cursor::figure::Figure::intro_trail(trail);
                assert!(!trail_fig.overflowed, "intro trail figure must not overflow GPU buffers");
                saw_ripple |= trail.ripple.is_some();
                max_prints = max_prints.max(trail.prints.len());
            }
            if intro.elapsed > HOP_END && intro.elapsed < WALK_END {
                walk_scales.push(last.draw_unit);
            }
            if last.done {
                break;
            }
        }
        cat.finish_intro((pointer / 0.9).as_vec2());

        assert!(last.done);
        assert!(intro.can_interrupt());
        assert_eq!(land_cues, 1);
        assert_eq!(meow_cues, 1);
        assert!(saw_ripple);
        assert!(max_prints >= 2, "expected multiple overlapping fading paw prints");
        assert!(walk_scales.len() > 20);
        for pair in walk_scales.windows(2) {
            assert!(pair[1] <= pair[0] + 1e-6, "scale should shrink monotonically while walking into depth");
        }
        assert!((last.draw_unit - 0.9).abs() < 1e-4, "must end at 1.0x unit");
        let expected_target = pointer - dvec2(f64::from(REACH) * 0.9, 0.0);
        assert!(last.screen_at.distance(expected_target) < 1.0, "must end beside the live pointer");
    }

    #[test]
    fn giant_user_size_clamps_peak_scale_to_safe_gpu_bounds() {
        let intro = Intro::new(dvec2(0.0, 0.0), dvec2(1440.0, 900.0), 1.0, 2.7, 2.0, 72.0);
        let side_px = f64::from(HALF_SIZE) * 2.0 * (intro.base_unit * intro.peak_scale) * 2.0;
        assert!(side_px <= 2048.5, "physical intro window must fit within GPU limits: {side_px}");
    }
}
