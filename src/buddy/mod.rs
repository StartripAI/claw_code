pub mod companion;
#[path = "CompanionSprite.rs"]
pub mod companion_sprite;
pub mod prompt;
pub mod sprites;
pub mod types;
#[path = "useBuddyNotification.rs"]
pub mod use_buddy_notification;

pub fn module_names() -> &'static [&'static str] {
    &[
        "CompanionSprite",
        "companion",
        "prompt",
        "sprites",
        "types",
        "useBuddyNotification",
    ]
}
