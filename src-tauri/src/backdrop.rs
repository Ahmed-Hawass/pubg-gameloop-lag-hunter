// backdrop.rs - Windows window material (Mica on Win11 22H2+, Acrylic on
// Win10 1809+) plus the system accent read. The decision logic is pure so it
// can be tested without a live window; a host that cannot prove the material
// gets Backdrop::None (solid UI surface), never a transparent frame.

use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

/// Windows 11 22H2 is the first build with stable, interactive Mica.
pub const MICA_MIN_BUILD: u32 = 22621;
/// Windows 10 1809 introduced the acrylic backdrop API.
pub const ACRYLIC_MIN_BUILD: u32 = 17763;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    None,
    MicaDark,
    MicaLight,
    AcrylicDark,
    AcrylicLight,
}

/// Pick the window material for this host. High contrast, disabled
/// transparency, or a missing desktop composition all force the solid
/// fallback: painting a transparent shell without a material would leave
/// the window see-through.
pub fn plan_backdrop(
    build: u32,
    light: bool,
    transparency: bool,
    high_contrast: bool,
    composition: bool,
) -> Backdrop {
    if high_contrast || !transparency || !composition {
        return Backdrop::None;
    }
    if build >= MICA_MIN_BUILD {
        if light {
            Backdrop::MicaLight
        } else {
            Backdrop::MicaDark
        }
    } else if build >= ACRYLIC_MIN_BUILD {
        if light {
            Backdrop::AcrylicLight
        } else {
            Backdrop::AcrylicDark
        }
    } else {
        Backdrop::None
    }
}

/// Windows build number (CurrentBuildNumber). 0 when unreadable, which the
/// planner treats as unsupported.
pub fn windows_build() -> u32 {
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion")
        .and_then(|key| key.get_value::<String, _>("CurrentBuildNumber"))
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

/// Settings > Personalization > Transparency effects. Missing value means
/// the Windows default (on).
pub fn transparency_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize")
        .and_then(|key| key.get_value::<u32, _>("EnableTransparency"))
        .map(|value| value != 0)
        .unwrap_or(true)
}

/// DWM composition (desktop effects) enabled - false over some remote
/// sessions and when basic/classic themes disable it.
pub fn composition_enabled() -> bool {
    let mut enabled: windows_sys::Win32::Foundation::BOOL = 0;
    let hr = unsafe { windows_sys::Win32::Graphics::Dwm::DwmIsCompositionEnabled(&mut enabled) };
    hr >= 0 && enabled != 0
}

/// High Contrast mode - the OS replaces every surface, so the app must not
/// paint a material behind it.
pub fn high_contrast_active() -> bool {
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            std::mem::size_of::<HIGHCONTRASTW>() as u32,
            (&mut hc as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };
    ok != 0 && (hc.dwFlags & HCF_HIGHCONTRASTON) != 0
}

/// System accent from HKCU\...\DWM\AccentColor. DWM stores it as
/// 0xAABBGGRR (COLORREF); returns #rrggbb, or None when unreadable.
pub fn accent_color_hex() -> Option<String> {
    let value = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\DWM")
        .and_then(|key| key.get_value::<u32, _>("AccentColor"))
        .ok()?;
    let r = value & 0xFF;
    let g = (value >> 8) & 0xFF;
    let b = (value >> 16) & 0xFF;
    Some(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// Live plan for this host and resolved theme.
pub fn current_plan(light: bool) -> Backdrop {
    plan_backdrop(
        windows_build(),
        light,
        transparency_enabled(),
        high_contrast_active(),
        composition_enabled(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mica_on_win11_22h2_for_both_themes() {
        assert_eq!(
            plan_backdrop(22621, false, true, false, true),
            Backdrop::MicaDark
        );
        assert_eq!(
            plan_backdrop(26100, true, true, false, true),
            Backdrop::MicaLight
        );
    }

    #[test]
    fn acrylic_between_win10_1809_and_win11_21h2() {
        assert_eq!(
            plan_backdrop(17763, false, true, false, true),
            Backdrop::AcrylicDark
        );
        assert_eq!(
            plan_backdrop(19045, true, true, false, true),
            Backdrop::AcrylicLight
        );
        assert_eq!(
            plan_backdrop(22000, false, true, false, true),
            Backdrop::AcrylicDark
        );
    }

    #[test]
    fn unsupported_hosts_fall_back_to_solid() {
        assert_eq!(
            plan_backdrop(17134, false, true, false, true),
            Backdrop::None
        );
        assert_eq!(plan_backdrop(0, false, true, false, true), Backdrop::None);
    }

    #[test]
    fn transparency_contrast_and_composition_gate_the_material() {
        assert_eq!(
            plan_backdrop(26100, false, false, false, true),
            Backdrop::None
        );
        assert_eq!(
            plan_backdrop(26100, false, true, true, true),
            Backdrop::None
        );
        assert_eq!(
            plan_backdrop(26100, false, true, false, false),
            Backdrop::None
        );
    }
}
