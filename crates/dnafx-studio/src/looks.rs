//! How each model looks: generic colour cues of the gear a model is inspired by, never logos or names.

/// Colours of an amp head or cab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gear {
    pub tolex: u32,
    pub panel: u32,
    /// Text and knob labels on the panel.
    pub panel_ink: u32,
    pub knob: u32,
    pub grille: u32,
    pub weave: u32,
    pub piping: u32,
}

const BLACKFACE: Gear = Gear {
    tolex: 0x1b1b1b,
    panel: 0x161616,
    panel_ink: 0xf2f2f2,
    knob: 0x111111,
    grille: 0x8f9397,
    weave: 0xd8dadc,
    piping: 0xe8e8e8,
};
const TWEED: Gear = Gear {
    tolex: 0xc9a96e,
    panel: 0x6b4a2b,
    panel_ink: 0xf3e6c8,
    knob: 0x7a2e1e,
    grille: 0x4a1f1a,
    weave: 0x7e3a30,
    piping: 0x5a3b22,
};
const BRIT_STACK: Gear = Gear {
    tolex: 0x161616,
    panel: 0xd6b56d,
    panel_ink: 0x161616,
    knob: 0x161616,
    grille: 0x222222,
    weave: 0x8a8a8a,
    piping: 0xf0f0f0,
};
const BRIT_COMBO: Gear = Gear {
    tolex: 0x1a1a1a,
    panel: 0xb06a3a,
    panel_ink: 0x161616,
    knob: 0xe8e0cc,
    grille: 0x5a3b28,
    weave: 0xa07850,
    piping: 0xd6b56d,
};
const ORANGE: Gear = Gear {
    tolex: 0xe8731a,
    panel: 0xf1ead8,
    panel_ink: 0x161616,
    knob: 0x161616,
    grille: 0xcbb991,
    weave: 0x8d7a55,
    piping: 0xf1ead8,
};
const BOUTIQUE_SILVER: Gear = Gear {
    tolex: 0x232323,
    panel: 0xc3c7cb,
    panel_ink: 0x161616,
    knob: 0x161616,
    grille: 0x3a3a3a,
    weave: 0x9a9a9a,
    piping: 0xc3c7cb,
};
const DIAMOND_PLATE: Gear = Gear {
    tolex: 0x141414,
    panel: 0xa9adb1,
    panel_ink: 0x161616,
    knob: 0x161616,
    grille: 0x1a1a1a,
    weave: 0x4a4a4a,
    piping: 0x3a3a3a,
};
const ALL_BLACK: Gear = Gear {
    tolex: 0x151515,
    panel: 0x1e1e1e,
    panel_ink: 0xe6e6e6,
    knob: 0x0e0e0e,
    grille: 0x1c1c1c,
    weave: 0x555555,
    piping: 0x8a8a8a,
};
const WICKER: Gear = Gear {
    tolex: 0x161616,
    panel: 0x1e1e1e,
    panel_ink: 0xe6e6e6,
    knob: 0x0e0e0e,
    grille: 0xb99b6a,
    weave: 0x7d6440,
    piping: 0x8a8a8a,
};
const BLUE_GLOW: Gear = Gear {
    tolex: 0x161616,
    panel: 0x1b2a40,
    panel_ink: 0x8fc3ff,
    knob: 0x0e0e0e,
    grille: 0x2a2a2a,
    weave: 0x6a7a8a,
    piping: 0x8fc3ff,
};
const CREAM: Gear = Gear {
    tolex: 0xe9e1cb,
    panel: 0x2a2a2a,
    panel_ink: 0xe9e1cb,
    knob: 0xe9e1cb,
    grille: 0x8a6b4a,
    weave: 0xc2a47e,
    piping: 0x2a2a2a,
};
const RED_BOUTIQUE: Gear = Gear {
    tolex: 0x7a1f1f,
    panel: 0xe9e1cb,
    panel_ink: 0x161616,
    knob: 0x161616,
    grille: 0x2e2a26,
    weave: 0x9a8a70,
    piping: 0xe9e1cb,
};
const SOLID_STATE: Gear = Gear {
    tolex: 0x1a1a1a,
    panel: 0x2b2b2b,
    panel_ink: 0xe6e6e6,
    knob: 0x0e0e0e,
    grille: 0x9ea2a6,
    weave: 0x3a3a3a,
    piping: 0x9ea2a6,
};
const WOOD: Gear = Gear {
    tolex: 0x8a5a2b,
    panel: 0xeadcc0,
    panel_ink: 0x3a2a1a,
    knob: 0x3a2a1a,
    grille: 0x5a4030,
    weave: 0x9a7a5a,
    piping: 0x5a3b22,
};
const DEFAULT: Gear = Gear {
    tolex: 0x1c1a18,
    panel: 0xd6b56d,
    panel_ink: 0x161616,
    knob: 0x161616,
    grille: 0x2e2822,
    weave: 0x9a8a70,
    piping: 0xcfc6b0,
};

/// Amp and cab model name prefixes, longest-first where they overlap.
const GEAR: &[(&str, Gear)] = &[
    ("59 US BASS", TWEED),
    ("US BLUES", TWEED),
    ("BLUES", TWEED),
    ("US BASS", TWEED),
    ("65 US", BLACKFACE),
    ("US ", BLACKFACE),
    ("SONIC", BLACKFACE),
    ("J800", BRIT_STACK),
    ("J900", BRIT_STACK),
    ("PLX", BRIT_STACK),
    ("1960", BRIT_STACK),
    ("JET", BRIT_STACK),
    ("UK", BRIT_COMBO),
    ("ROCK VRB", ORANGE),
    ("CITRUS", ORANGE),
    ("TRI REC", DIAMOND_PLATE),
    ("REC ", DIAMOND_PLATE),
    ("MARK", WICKER),
    ("SLOW", BOUTIQUE_SILVER),
    ("REGAL", BOUTIQUE_SILVER),
    ("TWO STONES", BOUTIQUE_SILVER),
    ("CARDEFF", BOUTIQUE_SILVER),
    ("KOCHE", BOUTIQUE_SILVER),
    ("CAROL", CREAM),
    ("DR.ZEE", RED_BOUTIQUE),
    ("HUGEN", BLUE_GLOW),
    ("JAZZ", SOLID_STATE),
    ("ACOUSTIC", WOOD),
    ("E650", ALL_BLACK),
    ("POWER BELL", ALL_BLACK),
    ("BLACKNIGHT", ALL_BLACK),
    ("EAGLE", ALL_BLACK),
    ("HWT", ALL_BLACK),
    ("PV ", ALL_BLACK),
    ("EV ", ALL_BLACK),
    ("HT", ALL_BLACK),
    ("GAS STATION", ALL_BLACK),
];

pub fn gear(model: &str) -> Gear {
    GEAR.iter()
        .find(|(prefix, _)| model.starts_with(prefix))
        .map_or(DEFAULT, |(_, g)| *g)
}

/// Speaker grid (columns, rows) from a cab name ending in e.g. 112, 212, 410 or 412.
pub fn speakers(model: &str) -> (u8, u8) {
    let digits: String = model
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    let count = digits.chars().last().and_then(|c| c.to_digit(10));
    match count {
        Some(2) => (2, 1),
        Some(4) => (2, 2),
        _ => (1, 1),
    }
}

/// Body colour of pedals with a well-known original; the rest keep their block colour.
const PEDALS: &[(&str, u32)] = &[
    ("CRY WAH", 0x232323),
    ("535 WAH", 0x3a3a3a),
    ("YELLOW COMP", 0xf2c230),
    ("BLUE COMP", 0x2f6fd6),
    ("TUBE DR", 0x2b2b2b),
    ("808", 0x3d8b4f),
    ("PURE BOOST", 0xe8e3d6),
    ("FLEX BOOST", 0xb0b4b8),
    ("BLACK RAT", 0x1d1d1d),
    ("GREY FAZE", 0x9a9a9a),
    ("MUFFY", 0xc9ccd0),
    ("MTL ZONE", 0x3b3b3b),
    ("MTL MASTER", 0x2a2a2a),
    ("OBSESSIVE DIST", 0xeeeeee),
    ("FULL DRV", 0x4a6fa8),
    ("SHRED", 0xc8a24a),
    ("BEEBEE PRE", 0xb8b0a8),
    ("BEEBEE +", 0xb8b0a8),
    ("RIET", 0xc0392b),
    ("GOLD CLON", 0xd4af37),
    ("NOISE KILLER", 0xeeeeee),
    ("INTEL REDUCER", 0x3a3a3a),
    ("PHASER", 0xf07a1a),
    ("FLANGER", 0x6b4c9a),
    ("ANA-CHORUS", 0x7fb6e0),
    ("VIBRATO", 0x3f6fc4),
    ("SLOW GEAR", 0xeeeeee),
    ("ANALOG", 0x2e6b45),
    ("TAPE", 0xd9cfb2),
];

pub fn pedal(model: &str) -> Option<u32> {
    PEDALS
        .iter()
        .find(|(name, _)| model == *name)
        .map(|(_, c)| *c)
}

#[cfg(test)]
mod tests {
    use super::{BLACKFACE, BRIT_STACK, DEFAULT, TWEED, gear, pedal, speakers};

    #[test]
    fn models_map_to_their_family() {
        assert_eq!(gear("65 US DX"), BLACKFACE);
        assert_eq!(gear("US BLUES OD"), TWEED);
        assert_eq!(gear("US BASS 410"), TWEED);
        assert_eq!(gear("1960 412"), BRIT_STACK);
        assert_eq!(gear("EMPTY"), DEFAULT);
    }

    #[test]
    fn speaker_grid_follows_the_cab_name() {
        assert_eq!(speakers("US DLX 112"), (1, 1));
        assert_eq!(speakers("UK 212"), (2, 1));
        assert_eq!(speakers("REC 412"), (2, 2));
        assert_eq!(speakers("REGAL TONE 110"), (1, 1));
        assert_eq!(speakers("ACOUSTIC112"), (1, 1));
        assert_eq!(speakers("EMPTY"), (1, 1));
    }

    #[test]
    fn only_exact_pedal_names_get_a_colour() {
        assert_eq!(pedal("808"), Some(0x3d8b4f));
        assert_eq!(pedal("FAT PHASER"), None);
    }

    #[test]
    fn every_pedal_colour_names_a_real_model() {
        let models: Vec<&str> = dnafx::catalog::catalog()
            .blocks
            .iter()
            .flat_map(|b| b.effects.iter().map(|e| e.name.as_str()))
            .collect();
        for (name, _) in super::PEDALS {
            assert!(models.contains(name), "{name}");
        }
    }
}
