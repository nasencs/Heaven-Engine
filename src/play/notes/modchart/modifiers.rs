//! The built-in modifiers a modchart can set, with their script names and neutral values.

/// One built-in modifier. Values are plain numbers; [`Modifier::neutral`] is the value that
/// changes nothing (0 for most, 1 for multipliers such as `scale` or `speed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    // Placement, in pixels / degrees.
    X,
    Y,
    Z,
    Angle,
    RotateX,
    RotateY,
    RotateZ,
    Fov,
    Centered,
    Reverse,
    Flip,
    Invert,
    // Scale and visibility.
    Scale,
    ScaleX,
    ScaleY,
    Alpha,
    Stealth,
    Dark,
    Hidden,
    HiddenOffset,
    Sudden,
    SuddenOffset,
    // Spin.
    Confusion,
    Dizzy,
    Orient,
    // Note path.
    Drunk,
    DrunkSpeed,
    Tipsy,
    TipsySpeed,
    Tornado,
    Bumpy,
    Wave,
    Beat,
    Zigzag,
    Square,
    Vibrate,
    PathAngle,
    // Scroll.
    Speed,
    Boost,
    Brake,
}

impl Modifier {
    pub const ALL: [Self; 40] = [
        Self::X,
        Self::Y,
        Self::Z,
        Self::Angle,
        Self::RotateX,
        Self::RotateY,
        Self::RotateZ,
        Self::Fov,
        Self::Centered,
        Self::Reverse,
        Self::Flip,
        Self::Invert,
        Self::Scale,
        Self::ScaleX,
        Self::ScaleY,
        Self::Alpha,
        Self::Stealth,
        Self::Dark,
        Self::Hidden,
        Self::HiddenOffset,
        Self::Sudden,
        Self::SuddenOffset,
        Self::Confusion,
        Self::Dizzy,
        Self::Orient,
        Self::Drunk,
        Self::DrunkSpeed,
        Self::Tipsy,
        Self::TipsySpeed,
        Self::Tornado,
        Self::Bumpy,
        Self::Wave,
        Self::Beat,
        Self::Zigzag,
        Self::Square,
        Self::Vibrate,
        Self::PathAngle,
        Self::Speed,
        Self::Boost,
        Self::Brake,
    ];

    pub const COUNT: usize = Self::ALL.len();

    /// Index into a per-lane value array.
    pub fn index(self) -> usize {
        self as usize
    }

    /// The canonical script name (`snake_case`).
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
            Self::Z => "z",
            Self::Angle => "angle",
            Self::RotateX => "rotate_x",
            Self::RotateY => "rotate_y",
            Self::RotateZ => "rotate_z",
            Self::Fov => "fov",
            Self::Centered => "centered",
            Self::Reverse => "reverse",
            Self::Flip => "flip",
            Self::Invert => "invert",
            Self::Scale => "scale",
            Self::ScaleX => "scale_x",
            Self::ScaleY => "scale_y",
            Self::Alpha => "alpha",
            Self::Stealth => "stealth",
            Self::Dark => "dark",
            Self::Hidden => "hidden",
            Self::HiddenOffset => "hidden_offset",
            Self::Sudden => "sudden",
            Self::SuddenOffset => "sudden_offset",
            Self::Confusion => "confusion",
            Self::Dizzy => "dizzy",
            Self::Orient => "orient",
            Self::Drunk => "drunk",
            Self::DrunkSpeed => "drunk_speed",
            Self::Tipsy => "tipsy",
            Self::TipsySpeed => "tipsy_speed",
            Self::Tornado => "tornado",
            Self::Bumpy => "bumpy",
            Self::Wave => "wave",
            Self::Beat => "beat",
            Self::Zigzag => "zigzag",
            Self::Square => "square",
            Self::Vibrate => "vibrate",
            Self::PathAngle => "path_angle",
            Self::Speed => "speed",
            Self::Boost => "boost",
            Self::Brake => "brake",
        }
    }

    /// Looks a modifier up by its canonical name (exact, no aliases).
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The value that leaves notes untouched.
    pub fn neutral(self) -> f32 {
        match self {
            Self::Scale
            | Self::ScaleX
            | Self::ScaleY
            | Self::Alpha
            | Self::DrunkSpeed
            | Self::TipsySpeed
            | Self::Speed => 1.0,
            Self::Fov => 45.0,
            _ => 0.0,
        }
    }

    /// Short description for the script API docs.
    pub fn summary(self) -> &'static str {
        match self {
            Self::X | Self::Y | Self::Z => "offset in pixels (z points at the viewer)",
            Self::Angle => "sprite rotation in degrees",
            Self::RotateX | Self::RotateY | Self::RotateZ => {
                "rotates the whole strumline in 3D around its centre, in degrees"
            }
            Self::Fov => "perspective field of view in degrees (default 45)",
            Self::Centered => "1 moves the receptors to the vertical centre",
            Self::Reverse => "1 flips the scroll direction (0.5 = notes meet the receptors flat)",
            Self::Flip => "1 mirrors the lanes",
            Self::Invert => "1 swaps neighbouring lanes",
            Self::Scale | Self::ScaleX | Self::ScaleY => "size multiplier (default 1)",
            Self::Alpha => "opacity multiplier of notes and receptors (default 1)",
            Self::Stealth => "1 makes the notes invisible",
            Self::Dark => "1 makes the receptors invisible",
            Self::Hidden => "1 hides notes as they get close to the receptors",
            Self::Sudden => "1 hides notes until they get close to the receptors",
            Self::HiddenOffset | Self::SuddenOffset => "moves the hidden/sudden fade, in pixels",
            Self::Confusion => "spin, in full turns per beat",
            Self::Dizzy => "spin by distance, in full turns per beat away from the receptor",
            Self::Orient => "1 points the notes along their path",
            Self::Drunk => "sways the notes sideways along the path",
            Self::Tipsy => "bobs the notes and receptors up and down",
            Self::DrunkSpeed | Self::TipsySpeed => "speed multiplier of drunk / tipsy (default 1)",
            Self::Tornado => "swings the notes across the lanes",
            Self::Bumpy => "moves the notes in and out of the screen (z) along the path",
            Self::Wave => "notes speed up and slow down along the path",
            Self::Beat => "notes jolt sideways on every beat",
            Self::Zigzag => "zigzag path",
            Self::Square => "square-wave path",
            Self::Vibrate => "random jitter, in units of 20 pixels",
            Self::PathAngle => "direction the notes come from, in degrees",
            Self::Speed => "scroll speed multiplier (default 1)",
            Self::Boost => "notes speed up as they approach",
            Self::Brake => "notes slow down as they approach",
        }
    }
}

/// Values of every modifier for one lane.
pub type LaneMods = [f32; Modifier::COUNT];

/// Every modifier at its neutral value.
pub fn neutral_lane_mods() -> LaneMods {
    let mut out = [0.0; Modifier::COUNT];
    for m in Modifier::ALL {
        out[m.index()] = m.neutral();
    }
    out
}
