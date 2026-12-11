//! Camera math for the viewer: an orbit camera around a target with turntable and trackball
//! rotation, pan, zoom about a point (zoom to cursor), perspective and orthographic projection
//! with reversed-Z depth, near/far fitted to the scene bounds, standard views, fit-to-sphere and
//! eased transitions between poses.
//!
//! Conventions: right-handed world, `+Z` up by default. The camera looks along its local `-Z`
//! with local `+Y` up; `rotation` maps camera-local to world. The orthographic view height is
//! tied to the orbit distance (`2 * distance * tan(fov/2)`), so switching projection keeps the
//! model the same size on screen and zoom works the same way in both.

use glam::{Mat4, Quat, Vec3};

/// Vertical field of view of the perspective projection.
pub const FOV_Y: f32 = 30.0_f32 * std::f32::consts::PI / 180.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Projection {
    Perspective,
    Orthographic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RotateMode {
    /// Yaw about the world up axis, pitch about the camera's right axis; the horizon stays level.
    Turntable,
    /// Free rotation about the axis perpendicular to the drag.
    Trackball,
}

/// One of the seven standard views. `From(axis, sign)`: the camera sits on that side of the
/// model and looks back at it (the view cube face you clicked faces you).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StandardView {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
    Iso,
}

impl StandardView {
    pub const ALL: [StandardView; 7] = [
        StandardView::PosX,
        StandardView::NegX,
        StandardView::PosY,
        StandardView::NegY,
        StandardView::PosZ,
        StandardView::NegZ,
        StandardView::Iso,
    ];

    pub fn label(self) -> &'static str {
        match self {
            StandardView::PosX => "+X",
            StandardView::NegX => "\u{2212}X",
            StandardView::PosY => "+Y",
            StandardView::NegY => "\u{2212}Y",
            StandardView::PosZ => "+Z",
            StandardView::NegZ => "\u{2212}Z",
            StandardView::Iso => "Iso",
        }
    }

    /// The unit vector from the target towards the eye.
    pub fn eye_direction(self) -> Vec3 {
        match self {
            StandardView::PosX => Vec3::X,
            StandardView::NegX => -Vec3::X,
            StandardView::PosY => Vec3::Y,
            StandardView::NegY => -Vec3::Y,
            StandardView::PosZ => Vec3::Z,
            StandardView::NegZ => -Vec3::Z,
            StandardView::Iso => Vec3::new(1.0, -1.0, 0.8).normalize(),
        }
    }
}

/// Where the camera is: what `Camera` animates between and what saved views store.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CameraPose {
    pub target: [f32; 3],
    /// Camera-to-world rotation as `[x, y, z, w]`.
    pub rotation: [f32; 4],
    pub distance: f32,
}

#[derive(Clone, Copy, Debug)]
struct Transition {
    from: CameraPose,
    to: CameraPose,
    start: f64,
    duration: f64,
}

#[derive(Clone, Debug)]
pub struct Camera {
    pub target: Vec3,
    pub rotation: Quat,
    pub distance: f32,
    pub projection: Projection,
    pub rotate_mode: RotateMode,
    /// World up for turntable rotation and standard views.
    pub up: Vec3,
    /// The scene's bounding sphere, which near/far are fitted to.
    pub scene_center: Vec3,
    pub scene_radius: f32,
    transition: Option<Transition>,
}

impl Default for Camera {
    fn default() -> Self {
        let mut camera = Self {
            target: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            distance: 5.0,
            projection: Projection::Perspective,
            rotate_mode: RotateMode::Turntable,
            up: Vec3::Z,
            scene_center: Vec3::ZERO,
            scene_radius: 1.0,
            transition: None,
        };
        camera.rotation = camera.view_rotation(StandardView::Iso.eye_direction());
        camera
    }
}

/// Ease-out cubic.
pub fn ease_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        self.target + self.rotation * Vec3::new(0.0, 0.0, self.distance)
    }

    /// Unit vector the camera looks along.
    pub fn forward(&self) -> Vec3 {
        self.rotation * -Vec3::Z
    }

    pub fn right(&self) -> Vec3 {
        self.rotation * Vec3::X
    }

    pub fn camera_up(&self) -> Vec3 {
        self.rotation * Vec3::Y
    }

    pub fn view(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation, self.eye()).inverse()
    }

    /// Half the height of the view, in world units, on the plane through the target.
    pub fn half_height(&self) -> f32 {
        self.distance * (FOV_Y * 0.5).tan()
    }

    /// World length of one screen pixel on the focal plane (through the target).
    pub fn world_per_pixel(&self, height_px: f32) -> f32 {
        2.0 * self.half_height() / height_px.max(1.0)
    }

    /// Near and far distances (positive, along the view direction) that enclose the scene's
    /// bounding sphere with a margin, so neither a 1 mm part nor a 10 m domain is clipped.
    /// Orthographic near may be negative (geometry behind the eye is still visible).
    pub fn near_far(&self) -> (f32, f32) {
        let r = self.scene_radius.max(1e-6) * 1.05;
        let dz = (self.scene_center - self.eye()).dot(self.forward());
        match self.projection {
            Projection::Perspective => {
                let far = (dz + r).max(r * 1e-3);
                // Reversed-Z float depth keeps precision with a small near plane; still keep it
                // a sane fraction of the far plane.
                let near = (dz - r).max(far * 1e-5).max(1e-7);
                (near, far)
            }
            Projection::Orthographic => (dz - r, dz + r),
        }
    }

    /// Projection with reversed Z (near maps to depth 1, far to 0).
    pub fn proj(&self, aspect: f32) -> Mat4 {
        let aspect = aspect.max(1e-3);
        let (near, far) = self.near_far();
        match self.projection {
            Projection::Perspective => Mat4::perspective_rh(FOV_Y, aspect, far, near),
            Projection::Orthographic => {
                let h = self.half_height();
                let w = h * aspect;
                Mat4::orthographic_rh(-w, w, -h, h, far, near)
            }
        }
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj(aspect) * self.view()
    }

    /// The rotation that puts the eye on the `eye_dir` side of the target, with world `up` kept
    /// up (for views along `up` itself, world `+Y` is up on screen).
    pub fn view_rotation(&self, eye_dir: Vec3) -> Quat {
        let back = eye_dir.normalize_or_zero();
        let up_hint = if back.cross(self.up).length_squared() < 1e-6 {
            if self.up.abs_diff_eq(Vec3::Z, 1e-6) || self.up.abs_diff_eq(-Vec3::Z, 1e-6) {
                Vec3::Y * self.up.z.signum()
            } else {
                Vec3::Z
            }
        } else {
            self.up
        };
        let right = up_hint.cross(back).normalize();
        let cam_up = back.cross(right);
        Quat::from_mat3(&glam::Mat3::from_cols(right, cam_up, back)).normalize()
    }

    pub fn pose(&self) -> CameraPose {
        CameraPose {
            target: self.target.to_array(),
            rotation: self.rotation.to_array(),
            distance: self.distance,
        }
    }

    pub fn set_pose(&mut self, pose: CameraPose) {
        self.target = Vec3::from(pose.target);
        self.rotation = Quat::from_array(pose.rotation).normalize();
        self.distance = pose.distance;
    }

    /// Distance at which a sphere of `radius` fills the view (with a margin) at `aspect`.
    pub fn fit_distance(radius: f32, aspect: f32) -> f32 {
        let half_y = FOV_Y * 0.5;
        let half_x = (half_y.tan() * aspect.max(1e-3)).atan();
        let half = half_y.min(half_x);
        (radius.max(1e-9) * 1.08) / half.sin()
    }

    /// The pose that frames the sphere (`center`, `radius`) from the current direction.
    pub fn fit_pose(&self, center: Vec3, radius: f32, aspect: f32) -> CameraPose {
        CameraPose {
            target: center.to_array(),
            rotation: self.rotation.to_array(),
            distance: Self::fit_distance(radius, aspect),
        }
    }

    /// The pose for a standard view, framing the scene sphere.
    pub fn standard_pose(&self, view: StandardView, aspect: f32) -> CameraPose {
        CameraPose {
            target: self.scene_center.to_array(),
            rotation: self.view_rotation(view.eye_direction()).to_array(),
            distance: Self::fit_distance(self.scene_radius, aspect),
        }
    }

    /// Moves to `pose`, animated over `duration_s` (0 = instantly, for reduced motion).
    pub fn animate_to(&mut self, pose: CameraPose, now: f64, duration_s: f64) {
        if duration_s <= 0.0 {
            self.transition = None;
            self.set_pose(pose);
            return;
        }
        self.transition = Some(Transition {
            from: self.pose(),
            to: pose,
            start: now,
            duration: duration_s,
        });
    }

    pub fn is_animating(&self) -> bool {
        self.transition.is_some()
    }

    /// Advances an animated transition to `now`. Returns `true` while it is still running.
    pub fn tick(&mut self, now: f64) -> bool {
        let Some(t) = self.transition else {
            return false;
        };
        let s = ((now - t.start) / t.duration).clamp(0.0, 1.0);
        let pose = interpolate(&t.from, &t.to, ease_out(s) as f32);
        self.set_pose(pose);
        if s >= 1.0 {
            self.transition = None;
            false
        } else {
            true
        }
    }

    /// Cancels a running transition where it is (a new drag takes over at once).
    pub fn stop_animation(&mut self) {
        self.transition = None;
    }

    /// Rotates for a drag of `delta` screen pixels in a view `height_px` tall.
    pub fn rotate(&mut self, delta: egui::Vec2, height_px: f32) {
        // A drag across the full view height turns the model ~180 degrees.
        let k = std::f32::consts::PI / height_px.max(1.0);
        match self.rotate_mode {
            RotateMode::Turntable => {
                let yaw = Quat::from_axis_angle(self.up, -delta.x * k);
                let rotation = (yaw * self.rotation).normalize();
                // Pitch, with the elevation clamped short of the poles (the horizon never
                // flips, however large the step).
                let limit = 89.5_f32.to_radians();
                let elevation = (rotation * Vec3::Z).dot(self.up).clamp(-1.0, 1.0).asin();
                let target = (elevation + delta.y * k).clamp(-limit, limit);
                let pitch = Quat::from_axis_angle(rotation * Vec3::X, -(target - elevation));
                self.rotation = (pitch * rotation).normalize();
            }
            RotateMode::Trackball => {
                let len = delta.length();
                if len <= 0.0 {
                    return;
                }
                let axis_cam = Vec3::new(delta.y, delta.x, 0.0) / len;
                let axis = self.rotation * axis_cam;
                let q = Quat::from_axis_angle(axis, -len * k);
                self.rotation = (q * self.rotation).normalize();
            }
        }
    }

    /// Rotates about the view axis (keyboard roll).
    pub fn roll(&mut self, angle: f32) {
        let q = Quat::from_axis_angle(self.forward(), angle);
        self.rotation = (q * self.rotation).normalize();
    }

    /// Pans so the model follows a drag of `delta` screen pixels.
    pub fn pan(&mut self, delta: egui::Vec2, height_px: f32) {
        let w = self.world_per_pixel(height_px);
        self.target += (-self.right() * delta.x + self.camera_up() * delta.y) * w;
    }

    /// Zooms by `factor` (< 1 zooms in) about world point `about`, which stays put on screen.
    pub fn zoom_about(&mut self, about: Vec3, factor: f32) {
        let factor = factor.clamp(1e-3, 1e3);
        let min_d = self.scene_radius.max(1e-6) * 1e-5;
        let new_distance = (self.distance * factor).max(min_d);
        let f = new_distance / self.distance;
        self.target = about + (self.target - about) * f;
        self.distance = new_distance;
    }

    /// A world-space ray through `screen_pos` (in `rect` coordinates): `(origin, direction)`.
    /// In orthographic mode all rays are parallel and start well in front of the scene.
    pub fn screen_to_ray(&self, screen_pos: egui::Pos2, rect: egui::Rect) -> (Vec3, Vec3) {
        let (ndc_x, ndc_y) = ndc(screen_pos, rect);
        let aspect = rect.width() / rect.height().max(1.0);
        let h = self.half_height();
        match self.projection {
            Projection::Perspective => {
                let t = (FOV_Y * 0.5).tan();
                let dir_cam = Vec3::new(ndc_x * t * aspect, ndc_y * t, -1.0);
                (self.eye(), (self.rotation * dir_cam).normalize())
            }
            Projection::Orthographic => {
                let on_plane = self.target
                    + self.right() * (ndc_x * h * aspect)
                    + self.camera_up() * (ndc_y * h);
                let back = self.distance + 2.0 * self.scene_radius.max(0.0);
                (on_plane - self.forward() * back, self.forward())
            }
        }
    }

    /// The point on the focal plane (through the target, facing the camera) under `screen_pos`.
    pub fn focal_point(&self, screen_pos: egui::Pos2, rect: egui::Rect) -> Vec3 {
        let (o, d) = self.screen_to_ray(screen_pos, rect);
        let n = self.forward();
        let denom = d.dot(n);
        if denom.abs() < 1e-9 {
            return self.target;
        }
        o + d * ((self.target - o).dot(n) / denom)
    }

    /// Where world `point` appears in `rect`; `None` behind a perspective camera.
    pub fn world_to_screen(&self, point: Vec3, rect: egui::Rect) -> Option<egui::Pos2> {
        let v = self.view().transform_point3(point);
        let aspect = rect.width() / rect.height().max(1.0);
        let (x, y) = match self.projection {
            Projection::Perspective => {
                if v.z >= 0.0 {
                    return None;
                }
                let t = (FOV_Y * 0.5).tan();
                ((v.x / -v.z) / (t * aspect), (v.y / -v.z) / t)
            }
            Projection::Orthographic => {
                let h = self.half_height();
                (v.x / (h * aspect), v.y / h)
            }
        };
        Some(egui::pos2(
            rect.left() + (x + 1.0) * 0.5 * rect.width(),
            rect.top() + (1.0 - y) * 0.5 * rect.height(),
        ))
    }
}

fn ndc(screen_pos: egui::Pos2, rect: egui::Rect) -> (f32, f32) {
    (
        ((screen_pos.x - rect.left()) / rect.width().max(1.0)) * 2.0 - 1.0,
        1.0 - ((screen_pos.y - rect.top()) / rect.height().max(1.0)) * 2.0,
    )
}

/// Interpolates poses: target linearly, rotation by slerp, distance geometrically.
pub fn interpolate(a: &CameraPose, b: &CameraPose, s: f32) -> CameraPose {
    let ta = Vec3::from(a.target);
    let tb = Vec3::from(b.target);
    let ra = Quat::from_array(a.rotation).normalize();
    let mut rb = Quat::from_array(b.rotation).normalize();
    if ra.dot(rb) < 0.0 {
        rb = -rb;
    }
    let da = a.distance.max(1e-12);
    let db = b.distance.max(1e-12);
    CameraPose {
        target: ta.lerp(tb, s).to_array(),
        rotation: ra.slerp(rb, s).normalize().to_array(),
        distance: (da.ln() + (db.ln() - da.ln()) * s).exp(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(800.0, 600.0))
    }

    fn approx(a: Vec3, b: Vec3, tol: f32) -> bool {
        (a - b).length() <= tol
    }

    #[test]
    fn standard_views_put_the_eye_on_the_named_side_with_up_kept() {
        let mut camera = Camera::default();
        for view in StandardView::ALL {
            let pose = camera.standard_pose(view, 1.0);
            camera.set_pose(pose);
            let back = -camera.forward();
            assert!(approx(back, view.eye_direction(), 1e-5), "{view:?}");
            if !matches!(view, StandardView::PosZ | StandardView::NegZ) {
                // World up projects to screen up.
                assert!(camera.camera_up().dot(Vec3::Z) > 0.5, "{view:?}");
            } else {
                assert!(approx(camera.camera_up(), Vec3::Y, 1e-5), "{view:?}");
            }
            // Right-handed camera frame.
            let r = camera.right().cross(camera.camera_up());
            assert!(approx(r, back, 1e-5));
        }
    }

    #[test]
    fn fit_frames_the_bounding_sphere_in_both_projections() {
        for projection in [Projection::Perspective, Projection::Orthographic] {
            for aspect in [0.5_f32, 1.0, 2.4] {
                let mut camera = Camera {
                    projection,
                    scene_center: Vec3::new(3.0, -2.0, 1.0),
                    scene_radius: 0.004,
                    ..Default::default()
                };
                camera.set_pose(camera.standard_pose(StandardView::Iso, aspect));
                let r =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0 * aspect, 600.0));
                // Points on the sphere along the camera's right/up axes stay inside the view.
                for dir in [
                    camera.right(),
                    -camera.right(),
                    camera.camera_up(),
                    -camera.camera_up(),
                ] {
                    let p = camera.scene_center + dir * camera.scene_radius;
                    let s = camera.world_to_screen(p, r).unwrap();
                    assert!(r.contains(s), "{projection:?} {aspect} {s:?}");
                }
                // ...and the sphere is not tiny: it spans at least half the short side.
                let a = camera
                    .world_to_screen(camera.scene_center - camera.camera_up() * 0.004, r)
                    .unwrap();
                let b = camera
                    .world_to_screen(camera.scene_center + camera.camera_up() * 0.004, r)
                    .unwrap();
                assert!((a.y - b.y).abs() > 0.5 * r.width().min(r.height()));
            }
        }
    }

    #[test]
    fn near_far_enclose_the_scene_at_millimetre_and_ten_metre_scales() {
        for radius in [0.001_f32, 10.0, 5000.0] {
            for projection in [Projection::Perspective, Projection::Orthographic] {
                let mut camera = Camera {
                    projection,
                    scene_center: Vec3::splat(radius),
                    scene_radius: radius,
                    ..Default::default()
                };
                camera.set_pose(camera.standard_pose(StandardView::Iso, 1.5));
                let vp = camera.view_proj(1.5);
                // Nearest and farthest points of the sphere along the view direction map into
                // the reversed-Z depth range (0, 1).
                for s in [-1.0_f32, 0.0, 1.0] {
                    let p = camera.scene_center + camera.forward() * radius * s;
                    let clip = vp * p.extend(1.0);
                    let depth = clip.z / clip.w;
                    assert!(
                        depth > 0.0 && depth < 1.0,
                        "{radius} {projection:?} {depth}"
                    );
                }
                // Reversed Z: nearer is larger.
                let near_p = camera.scene_center - camera.forward() * radius;
                let far_p = camera.scene_center + camera.forward() * radius;
                let dn = {
                    let c = vp * near_p.extend(1.0);
                    c.z / c.w
                };
                let df = {
                    let c = vp * far_p.extend(1.0);
                    c.z / c.w
                };
                assert!(dn > df);
            }
        }
    }

    #[test]
    fn screen_to_ray_and_world_to_screen_round_trip_in_both_projections() {
        for projection in [Projection::Perspective, Projection::Orthographic] {
            let mut camera = Camera {
                projection,
                scene_center: Vec3::new(2.5, 1.0, 0.5),
                scene_radius: 3.0,
                ..Default::default()
            };
            camera.set_pose(camera.standard_pose(StandardView::Iso, 800.0 / 600.0));
            let point = Vec3::new(3.25, 1.5, 0.5);
            let screen = camera.world_to_screen(point, rect()).unwrap();
            assert!(rect().contains(screen));
            let (o, d) = camera.screen_to_ray(screen, rect());
            let along = (point - o).dot(d);
            assert!(along > 0.0);
            assert!(approx(o + d * along, point, 1e-3), "{projection:?}");
        }
    }

    #[test]
    fn centre_ray_hits_the_target_and_ortho_rays_are_parallel() {
        let camera = Camera::default();
        let (o, d) = camera.screen_to_ray(rect().center(), rect());
        assert!(d.dot((camera.target - o).normalize()) > 0.99999);
        let ortho = Camera {
            projection: Projection::Orthographic,
            ..Default::default()
        };
        let (_, d1) = ortho.screen_to_ray(rect().left_top(), rect());
        let (_, d2) = ortho.screen_to_ray(rect().right_bottom(), rect());
        assert!(approx(d1, d2, 1e-6));
    }

    #[test]
    fn projection_switch_keeps_the_focal_plane_the_same_size() {
        let mut camera = Camera::default();
        let p = camera.target + camera.right() * 0.5 + camera.camera_up() * 0.3;
        let a = camera.world_to_screen(p, rect()).unwrap();
        camera.projection = Projection::Orthographic;
        let b = camera.world_to_screen(p, rect()).unwrap();
        assert!((a - b).length() < 0.5, "{a:?} {b:?}");
    }

    #[test]
    fn zoom_about_a_point_keeps_it_under_the_cursor() {
        for projection in [Projection::Perspective, Projection::Orthographic] {
            let mut camera = Camera {
                projection,
                ..Default::default()
            };
            let cursor = egui::pos2(600.0, 150.0);
            let (o, d) = camera.screen_to_ray(cursor, rect());
            let about = o + d * (camera.distance * 0.8);
            for factor in [0.5, 0.8, 1.7] {
                camera.zoom_about(about, factor);
                let s = camera.world_to_screen(about, rect()).unwrap();
                assert!((s - cursor).length() < 0.05, "{projection:?} {s:?}");
            }
        }
    }

    #[test]
    fn pan_moves_the_target_by_the_dragged_screen_distance() {
        let mut camera = Camera::default();
        let p = camera.target;
        let before = camera.world_to_screen(p, rect()).unwrap();
        camera.pan(egui::vec2(40.0, -25.0), rect().height());
        let after = camera.world_to_screen(p, rect()).unwrap();
        assert!(((after - before) - egui::vec2(40.0, -25.0)).length() < 0.05);
    }

    #[test]
    fn turntable_keeps_the_horizon_level_and_never_flips() {
        let mut camera = Camera::default();
        for _ in 0..200 {
            camera.rotate(egui::vec2(13.0, 31.0), 600.0);
            assert!(camera.right().dot(Vec3::Z).abs() < 1e-4);
            assert!(camera.camera_up().dot(Vec3::Z) >= -1e-4);
        }
    }

    #[test]
    fn transitions_ease_out_and_land_exactly() {
        let mut camera = Camera::default();
        let to = camera.standard_pose(StandardView::PosX, 1.0);
        camera.animate_to(to, 10.0, 0.2);
        assert!(camera.tick(10.1));
        assert!(!camera.tick(10.25));
        assert_eq!(camera.pose(), CameraPose { ..to });
        assert!(ease_out(0.5) > 0.5);
        // Reduced motion: instant.
        let back = camera.standard_pose(StandardView::Iso, 1.0);
        camera.animate_to(back, 11.0, 0.0);
        assert!(!camera.is_animating());
    }
}
