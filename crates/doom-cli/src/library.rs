//! The modules that come with doom itself, for `doom add` (SPEC.md section 12.5). They are source files like those of
//! anybody else: copied into the package, pinned, and allowed nothing unless somebody says so.

use std::path::Path;

pub(crate) struct Library {
    pub name: &'static str,
    modules: &'static [(&'static str, &'static str)],
}

const LIBRARIES: [Library; 3] = [
    Library { name: "ai", modules: &[("ai", include_str!("../../../library/ai/ai.doom"))] },
    Library { name: "chat", modules: &[("chat", include_str!("../../../library/ai/chat.doom"))] },
    Library {
        name: "ui",
        modules: &[
            ("ui", include_str!("../../../library/ui/ui.doom")),
            ("ui_chart", include_str!("../../../library/ui/ui_chart.doom")),
            ("ui_form", include_str!("../../../library/ui/ui_form.doom")),
            ("ui_part", include_str!("../../../library/ui/ui_part.doom")),
            ("ui_style", include_str!("../../../library/ui/ui_style.doom")),
            ("ui_text", include_str!("../../../library/ui/ui_text.doom")),
        ],
    },
];

/// The licence of doom, which travels with its modules.
pub(crate) const LICENCE: &str = include_str!("../../../LICENSE");

impl Library {
    /// The library that is meant by the bare name of one. Any other way to write a folder means that folder.
    pub fn named(folder: &Path) -> Option<&'static Library> {
        LIBRARIES.iter().find(|l| folder.as_os_str() == l.name)
    }

    /// All of its modules, each with its text.
    pub fn modules(&self) -> impl Iterator<Item = (&'static str, &'static str)> {
        self.modules.iter().copied()
    }

    pub fn module(&self, name: &str) -> Option<&'static str> {
        self.modules.iter().find(|(module, _)| *module == name).map(|(_, text)| *text)
    }
}
