use super::*;
use cart::gui_service::custom::Picture;
use windows_sys::Win32::Graphics::GdiPlus::GdipCreateBitmapFromScan0;

// Original Cart monograms. See assets/README.md.
fn badge(id: &str) -> (String, u32) {
    let (letters, color) = match id {
        "rust" => ("Rs", 0xff94452c),
        "php" => ("Ph", 0xff555c9b),
        "ruby" => ("Rb", 0xffa42f46),
        "kotlin" => ("Kt", 0xff713fab),
        "scala" => ("Sc", 0xffa23939),
        "dart" => ("Da", 0xff1165a1),
        "zig" => ("Z", 0xff9c5913),
        "lua" => ("Lu", 0xff294a93),
        "bun" => ("B", 0xff874f44),
        "deno" => ("De", 0xff203745),
        "maven" => ("M", 0xffac325c),
        "gradle" => ("Gr", 0xff13565a),
        "pnpm" => ("Pn", 0xff79510c),
        "cmake" => ("CM", 0xff275b9b),
        "llvm" => ("LL", 0xff4e6584),
        "gcc" => ("GC", 0xff365c54),
        "ffmpeg" => ("FF", 0xff21703a),
        _ => {
            let colors = [
                0xff246348, 0xff615294, 0xff165e74, 0xff944434, 0xff854878, 0xff456194,
            ];
            let hash = id
                .bytes()
                .fold(0usize, |h, c| h.wrapping_mul(31).wrapping_add(c as usize));
            let mut label: String = id
                .split(['-', '+', '.', '_'])
                .filter_map(|s| s.chars().next())
                .take(2)
                .collect();
            if label.is_empty() {
                label.push('?')
            }
            return (label.to_uppercase(), colors[hash % colors.len()]);
        }
    };
    (letters.into(), color)
}

impl Ui<'_, '_> {
    pub(super) fn tool_art(&self, i: usize, b: R, angle: f32) {
        let tool = &self.a.tools[i];
        let art = match tool.id.as_str() {
            "java" => Some(0),
            "node" => Some(1),
            "go" => Some(2),
            "python" => Some(3),
            _ => None,
        };
        if let Some(index) = art {
            self.d.art(index, b, angle);
            return;
        }
        self.custom_art(
            &tool.id,
            &tool.icon,
            self.a.custom.catalog.pictures.get(&tool.icon),
            b,
        );
    }
    pub(super) fn custom_art(&self, id: &str, icon: &str, picture: Option<&Picture>, b: R) {
        if let Some(p) = picture {
            let mut raw = std::ptr::null_mut();
            // The PBGRA buffer outlives this borrowed GDI+ bitmap.
            if unsafe {
                GdipCreateBitmapFromScan0(
                    p.width as i32,
                    p.height as i32,
                    p.width as i32 * 4,
                    0xe200b,
                    p.pixels.as_ptr(),
                    &mut raw,
                )
            } == 0
            {
                let (w, h) = (p.width as f32, p.height as f32);
                let scale = (b.w / w).min(b.h / h);
                self.d.g.image(
                    &Image(raw),
                    r(
                        b.x + (b.w - w * scale) / 2.,
                        b.y + (b.h - h * scale) / 2.,
                        w * scale,
                        h * scale,
                    ),
                    r(0., 0., w, h),
                );
                return;
            }
        }
        let (label, color) = badge(if icon.is_empty() || icon.starts_with("local:") {
            id
        } else {
            icon
        });
        let b = b.inset(b.w * 0.09);
        let rad = b.w * 0.29;
        self.d.box_(b, rad, mix(PAPER, color, 0.16), 0);
        self.d.box_(r(b.x, b.y, b.w, b.h * 0.94), rad, color, 0);
        self.d.label(
            b.shift(0., -b.h * 0.035),
            &label,
            Text::strong((b.h * if label.len() > 1 { 0.45 } else { 0.56 }).max(9.) as i32),
            PAPER,
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segment_initials_and_tool_badges() {
        assert_eq!(badge("my-compiler").0, "MC");
        assert_eq!(badge("maven").0, "M");
    }
}
