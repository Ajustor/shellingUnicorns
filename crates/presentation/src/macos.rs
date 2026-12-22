//! macOS : la touche Option comme Alt, faite par winit
//! (`WindowExtMacOS::set_option_as_alt`) ; la touche arrive alors avec Alt
//! et le caractère de base, que l'encodage Alt existant traite.

use domain::keys::OptionAsAlt;
use winit::platform::macos::{OptionAsAlt as WinitOptionAsAlt, WindowExtMacOS};
use winit::window::Window;

/// Le réglage du domaine en celui de winit.
fn to_winit(option: OptionAsAlt) -> WinitOptionAsAlt {
    match option {
        OptionAsAlt::None => WinitOptionAsAlt::None,
        OptionAsAlt::Left => WinitOptionAsAlt::OnlyLeft,
        OptionAsAlt::Right => WinitOptionAsAlt::OnlyRight,
        OptionAsAlt::Both => WinitOptionAsAlt::Both,
    }
}

/// Applique le réglage à la fenêtre.
pub fn set_option_as_alt(window: &Window, option: OptionAsAlt) {
    window.set_option_as_alt(to_winit(option));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case(OptionAsAlt::None, WinitOptionAsAlt::None)]
    #[case(OptionAsAlt::Left, WinitOptionAsAlt::OnlyLeft)]
    #[case(OptionAsAlt::Right, WinitOptionAsAlt::OnlyRight)]
    #[case(OptionAsAlt::Both, WinitOptionAsAlt::Both)]
    fn le_reglage_devient_celui_de_winit(
        #[case] option: OptionAsAlt,
        #[case] expected: WinitOptionAsAlt,
    ) {
        assert_eq!(to_winit(option), expected);
    }
}
