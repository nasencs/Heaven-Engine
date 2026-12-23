//! Building the scene and loading its sheets, images and the character pages near the cursor.

use super::*;

impl Scene {
    pub(super) fn new(model: &FreeplayModel, assets: &mut SceneAssets) -> Self {
        let wanted: Vec<(String, Option<i64>)> = selectable_characters(&model.characters)
            .map(|c| {
                let position = c.data.char_select.as_ref().and_then(|d| d.position);
                (c.id.clone(), position)
            })
            .collect();
        let slots = layout_slots(&wanted);
        let mut unlocks = VecDeque::new();
        let revealed = slots
            .iter()
            .enumerate()
            .map(|(slot, id)| {
                let Some(id) = id else {
                    return false;
                };
                let seen = assets
                    .save
                    .as_deref()
                    .is_none_or(|s| s.is_character_seen(id));
                if !seen {
                    unlocks.push_back(slot);
                }
                seen
            })
            .collect();
        let selected = slots
            .iter()
            .position(|id| id.as_deref() == Some(model.character_id.as_str()))
            .unwrap_or(4);
        let mut scene = Self {
            slots,
            revealed,
            unlocks,
            selected,
            remembered: model.character_id.clone(),
            phase: Phase::Loading,
            open_s: 0.0,
            loading_frames: 0,
            repeat: DirectionRepeat::default(),
            beat: 0,
            camera: [0.0, -150.0],
            icons_y: None,
            icons_settled: false,
            cursor_at: [[0.0; 2]; 3],
            denied: false,
            deselect_s: None,
            music: None,
            sheets: HashMap::new(),
            images: HashMap::new(),
            icon_bop: assets
                .mods
                .read_to_string_merged(&format!("{INTERFACE_DIR}/icon-bop/info.txt"))
                .map(|raw| parse_icon_bop(&raw))
                .unwrap_or_default(),
            props: None,
            cast: Vec::new(),
            icons: Vec::new(),
            halo: Vec::new(),
            halo_slot: None,
            nametag: None,
            video: None,
            static_noise: None,
        };
        scene.load_common(assets);
        scene.load_pages(&model.characters, assets);
        scene
    }

    fn load_sheet(&mut self, key: String, source: SheetSource, assets: &mut SceneAssets) {
        self.sheets.entry(key).or_insert_with(|| {
            ActorLoad::start(
                source,
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
            )
        });
    }

    fn load_image(&mut self, rel: String, assets: &SceneAssets) {
        if self.images.contains_key(&rel) {
            return;
        }
        // Without its size the image is missing or broken; drawn as nothing.
        let size = png_size(&assets.mods, &rel).unwrap_or(Vec2::ZERO);
        if size == Vec2::ZERO {
            crate::core::missing_assets::report_unresolved(rel, "image not found");
            return;
        }
        let image = load_menu_image(&assets.mods, &assets.asset_server, &rel);
        self.images.insert(rel, (image, size));
    }

    /// Art that does not depend on the characters.
    fn load_common(&mut self, assets: &mut SceneAssets) {
        for name in [
            "crowd",
            "char-select-stage",
            "bar-thing",
            "speakers",
            "dipshit-text",
        ] {
            let source = SheetSource::whole(&format!("{INTERFACE_DIR}/{name}"));
            self.load_sheet(name.to_string(), source, assets);
        }
        let lock = SheetSource {
            animations: labels(&[
                ("idle", "idle", false),
                ("selected", "selected", false),
                ("clicked", "clicked", false),
                ("unlock", "unlock", false),
            ]),
            tint_layer: Some("color"),
            ..SheetSource::whole(&format!("{INTERFACE_DIR}/lock"))
        };
        self.load_sheet("lock".to_string(), lock, assets);
        let locked = SheetSource {
            animations: default_animations(Role::Locked),
            ..SheetSource::whole(&format!("{DIR}/characters/locked"))
        };
        self.load_sheet(sheet_key(Role::Locked, LOCKED), locked, assets);
        for (name, looped) in [("confirm", true), ("denied", false)] {
            let mut source = SheetSource::whole(&format!("{INTERFACE_DIR}/char-selector-{name}"));
            source.kind = SheetKind::Sparrow;
            source.animations = labels(&[("play", "", looped)]);
            self.load_sheet(name.to_string(), source, assets);
        }
        for name in [
            "char-select-bg",
            "curtains",
            "char-light",
            "foreground-blur",
            "char-selector",
        ] {
            self.load_image(format!("{INTERFACE_DIR}/{name}.png"), assets);
        }
        self.load_image(nametag_path(LOCKED), assets);
    }

    /// Art of the characters on the current page and the ones around it.
    pub(super) fn load_pages(&mut self, characters: &PlayableCharacters, assets: &mut SceneAssets) {
        for slot in self.near_slots() {
            let Some(id) = self.slots.get(slot).cloned().flatten() else {
                continue;
            };
            let Some(data) = characters
                .get(&id)
                .and_then(|c| c.data.char_select.as_ref())
            else {
                continue;
            };
            let player = sprite_source(
                data.character_data.as_ref(),
                data.asset_path.as_deref(),
                Role::Player,
            )
            .unwrap_or_else(|| SheetSource {
                animations: default_animations(Role::Player),
                ..SheetSource::whole(&format!("{DIR}/characters/{id}"))
            });
            self.load_sheet(sheet_key(Role::Player, &id), player, assets);
            if let Some(partner) = data.gf.as_ref().and_then(|gf| {
                sprite_source(
                    gf.character_data.as_ref(),
                    gf.asset_path.as_deref(),
                    Role::Partner,
                )
            }) {
                self.load_sheet(sheet_key(Role::Partner, &id), partner, assets);
            }
            let icon = pixel_icon_path(&id, |rel| assets.mods.resolve_file(rel).is_some());
            if let Some(icon) = icon {
                let mut source = SheetSource::whole(&icon);
                source.kind = SheetKind::Sparrow;
                source.pixel_art = true;
                source.animations = labels(&[
                    ("idle", "idle0", true),
                    ("confirm", "confirm0", false),
                    ("confirm-hold", "confirm-hold0", true),
                ]);
                for anim in &mut source.animations {
                    anim.frame_rate = 10.0;
                }
                self.load_sheet(format!("icon:{id}"), source, assets);
            }
            self.load_image(nametag_path(&id), assets);
        }
    }

    /// Slots of the current page, the previous one and the next one.
    pub(super) fn near_slots(&self) -> std::ops::Range<usize> {
        let page = self.selected / SLOTS_PER_PAGE;
        let from = page.saturating_sub(1) * SLOTS_PER_PAGE;
        from..((page + 2) * SLOTS_PER_PAGE).min(self.slots.len())
    }

    pub(super) fn poll_loads(&mut self, assets: &mut SceneAssets) {
        for load in self.sheets.values_mut() {
            load.poll(
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
                &mut assets.images,
            );
        }
    }

    pub(super) fn loaded(&self, asset_server: &AssetServer) -> bool {
        self.sheets.values().all(|l| l.settled(asset_server))
            && self
                .images
                .values()
                .all(|(image, _)| image_settled(asset_server, image))
    }

    /// Character of a slot as the player sees it: `locked` until its lock opens.
    pub(super) fn shown_id(&self, slot: usize) -> &str {
        self.slots
            .get(slot)
            .and_then(Option::as_deref)
            .filter(|_| self.revealed.get(slot) == Some(&true))
            .unwrap_or(LOCKED)
    }
}
