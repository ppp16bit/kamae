use eframe::egui::{self, Event, Key, KeyboardShortcut, Modifiers};

use crate::core::camera::View;
use crate::core::prop::Shape;
use crate::core::skeleton::Bone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Undo,
    Redo,
    Mirror,
    Look(View),
    Recenter,
    Frame(Shot),
    CopyImage,
    SavePose,
    OpenPose,
    OpenPicture,
    Add,
    Duplicate,
    Remove,
    Activate(usize),
    AddProp(Shape),
    SelectProp(usize),
    AddNote,
    SelectNote(usize),
    CanvasOnly,
    ShowPanels,
    ToggleSun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    Everyone,
    Selected,
    Body,
    Head,
    Torso,
    HandLeft,
    HandRight,
    FootLeft,
    FootRight,
}

impl Shot {
    pub fn bones(self, selected: Option<Bone>) -> Vec<Bone> {
        use Bone::*;
        match self {
            Self::Everyone | Self::Body => Bone::ALL.to_vec(),
            Self::Head => Neck.branch(),
            Self::Torso => vec![
                Pelvis,
                Waist,
                Chest,
                Neck,
                ClavicleLeft,
                ClavicleRight,
                UpperArmLeft,
                UpperArmRight,
            ],
            Self::HandLeft => HandLeft.branch(),
            Self::HandRight => HandRight.branch(),
            Self::FootLeft => FootLeft.branch(),
            Self::FootRight => FootRight.branch(),
            Self::Selected => match selected.map(Bone::holder) {
                None | Some(Root | Pelvis) => Self::Body.bones(None),
                Some(Neck | Head) => Self::Head.bones(None),
                Some(Waist | Chest | ClavicleLeft | ClavicleRight) => Self::Torso.bones(None),
                Some(ForearmLeft) => UpperArmLeft.branch(),
                Some(ForearmRight) => UpperArmRight.branch(),
                Some(ShinLeft) => ThighLeft.branch(),
                Some(ShinRight) => ThighRight.branch(),
                Some(bone) => bone.branch(),
            },
        }
    }
}

const SHORTCUTS: [(Modifiers, Key, Command); 6] = [
    (
        Modifiers::COMMAND.plus(Modifiers::SHIFT),
        Key::Z,
        Command::Redo,
    ),
    (Modifiers::COMMAND, Key::Y, Command::Redo),
    (Modifiers::COMMAND, Key::Z, Command::Undo),
    (Modifiers::COMMAND, Key::S, Command::SavePose),
    (Modifiers::COMMAND, Key::O, Command::OpenPose),
    (Modifiers::COMMAND, Key::D, Command::Duplicate),
];
const KEYS: [(Key, Command); 12] = [
    (Key::Num1, Command::Look(View::Front)),
    (Key::Num2, Command::Look(View::ThreeQuarter)),
    (Key::Num3, Command::Look(View::Side)),
    (Key::Num4, Command::Look(View::Back)),
    (Key::Num0, Command::Recenter),
    (Key::Tab, Command::CanvasOnly),
    (Key::Escape, Command::ShowPanels),
    (Key::M, Command::Mirror),
    (Key::L, Command::ToggleSun),
    (Key::N, Command::AddNote),
    (Key::Delete, Command::Remove),
    (Key::F, Command::Frame(Shot::Selected)),
];

pub fn pressed(ctx: &egui::Context) -> Option<Command> {
    if ctx.text_edit_focused() {
        return None;
    }
    ctx.input_mut(|input| {
        let shortcut = SHORTCUTS.into_iter().find(|(modifiers, key, _)| {
            input.consume_shortcut(&KeyboardShortcut::new(*modifiers, *key))
        });
        if let Some((.., command)) = shortcut {
            return Some(command);
        }
        input.events.iter().find_map(|event| match event {
            Event::Copy => Some(Command::CopyImage),
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if modifiers.is_none() => KEYS
                .into_iter()
                .find_map(|(wanted, command)| (wanted == *key).then_some(command)),
            _ => None,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(ctx: &egui::Context, events: Vec<Event>, text: &mut String) -> Option<Command> {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut command = None;
        let mut output = ctx.run_ui(input, |ui| {
            command = pressed(ui.ctx());
            ui.text_edit_singleline(text);
        });
        output.textures_delta.clear();
        command
    }

    fn key(key: Key, modifiers: Modifiers, pressed: bool) -> Vec<Event> {
        vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }]
    }

    #[test]
    fn keys_give_their_commands_once_while_held() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        let side = Some(Command::Look(View::Side));
        let mut press = |events| frame(&ctx, events, &mut text);
        assert_eq!(press(key(Key::Num3, Modifiers::NONE, true)), side);
        assert_eq!(press(key(Key::Num3, Modifiers::NONE, true)), None);
        press(key(Key::Num3, Modifiers::NONE, false));
        assert_eq!(press(key(Key::Num3, Modifiers::NONE, true)), side);

        let command = Modifiers::COMMAND;
        assert_eq!(press(key(Key::Num1, command, true)), None);
        assert_eq!(press(key(Key::Z, command, true)), Some(Command::Undo));
        let shifted = command | Modifiers::SHIFT;
        assert_eq!(press(key(Key::Z, shifted, true)), Some(Command::Redo));
        assert_eq!(press(vec![Event::Copy]), Some(Command::CopyImage));
        let canvas = Some(Command::CanvasOnly);
        assert_eq!(press(key(Key::Tab, Modifiers::NONE, true)), canvas);
    }

    #[test]
    fn typing_in_a_field_never_triggers_a_command() {
        let ctx = egui::Context::default();
        let mut text = String::new();
        frame(&ctx, vec![], &mut text);
        frame(&ctx, key(Key::Tab, Modifiers::NONE, true), &mut text);
        frame(&ctx, vec![], &mut text);
        assert!(ctx.text_edit_focused());
        for typed in [Key::Num1, Key::M] {
            assert_eq!(
                frame(&ctx, key(typed, Modifiers::NONE, true), &mut text),
                None
            );
        }
        assert_eq!(frame(&ctx, vec![Event::Copy], &mut text), None);
        let tab = key(Key::Tab, Modifiers::NONE, true);
        assert_eq!(frame(&ctx, tab, &mut text), None);
    }
}
