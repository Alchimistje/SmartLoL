//! Items the game doesn't let you own together (one Last Whisper item, one Sheen item, one
//! Lifeline item, ...). The plant reads the groups from the game data and ships them in bundle
//! meta `item_groups`; the list here is for bundles without them.

use std::collections::HashSet;

use crate::ddragon::Names;

/// Groups of patch 16.24, at most one item of each.
const GROUPS: &[&[i32]] = &[
    &[1054, 1055, 1056, 1086, 1101, 1102, 1103, 1105, 1106, 1107, 1120, 3865, 3866, 3867, 3869, 3870, 3871, 3876, 3877], // Doran's Shield, Doran's Blade, Doran's Ring, Doran's Bow, Scorchclaw Pup, Gustwalker Hatchling, Mosstomper Seedling, Mosstomper Seedling, Gustwalker Hatchling, Scorchclaw Pup, Doran's Helm, World Atlas, Runic Compass, Bounty of Worlds, Celestial Opposition, Dream Maker, Zaz'Zak's Realmspike, Solstice Sleigh, Bloodsong
    &[1082, 3041], // Dark Seal, Mejai's Soulstealer
    &[1101, 1102, 1103, 1105, 1106, 1107], // Scorchclaw Pup, Gustwalker Hatchling, Mosstomper Seedling, Mosstomper Seedling, Gustwalker Hatchling, Scorchclaw Pup
    &[1101, 1102, 1103, 1105, 1106, 1107, 3865, 3866, 3867, 3869, 3870, 3871, 3876, 3877], // Scorchclaw Pup, Gustwalker Hatchling, Mosstomper Seedling, Mosstomper Seedling, Gustwalker Hatchling, Scorchclaw Pup, World Atlas, Runic Compass, Bounty of Worlds, Celestial Opposition, Dream Maker, Zaz'Zak's Realmspike, Solstice Sleigh, Bloodsong
    &[2003, 2031, 2033], // Health Potion, Refillable Potion, Corrupting Potion
    &[2051, 3112, 3177, 3184], // Guardian's Horn, Guardian's Orb, Guardian's Blade, Guardian's Hammer
    &[2420, 2421], // Seeker's Armguard, Shattered Armguard
    &[2510, 3057, 3078, 3100, 3508, 3877, 6662], // Dusk and Dawn, Sheen, Trinity Force, Lich Bane, Essence Reaver, Bloodsong, Iceborn Gauntlet
    &[2525, 3003, 3040, 3053, 3155, 3156, 6673], // Protoplasm Harness, Archangel's Staff, Seraph's Embrace, Sterak's Gage, Hexdrinker, Maw of Malmortius, Immortal Shieldbow
    &[2526, 2530], // Whispering Circlet, Diadem of Songs
    &[2526, 3003, 3004, 3070, 3119], // Whispering Circlet, Archangel's Staff, Manamune, Tear of the Goddess, Winter's Approach
    &[3002, 3742], // Trailblazer, Dead Man's Plate
    &[3003, 3040], // Archangel's Staff, Seraph's Embrace
    &[3004, 3042], // Manamune, Muramana
    &[3033, 3035, 3036, 3071, 3302, 6694], // Mortal Reminder, Last Whisper, Lord Dominik's Regards, Black Cleaver, Terminus, Serylda's Grudge
    &[3068, 6660, 6664], // Sunfire Aegis, Bami's Cinder, Hollow Radiance
    &[3074, 3077, 3748, 6631, 6698], // Ravenous Hydra, Tiamat, Titanic Hydra, Stridebreaker, Profane Hydra
    &[3075, 3076], // Thornmail, Bramble Vest
    &[3102, 3814, 4632], // Banshee's Veil, Edge of Night, Verdant Barrier
    &[3119, 3121], // Winter's Approach, Fimbulwinter
    &[3135, 3137, 3302, 4630, 8010], // Void Staff, Cryptbloom, Terminus, Blighting Jewel, Bloodletter's Curse
    &[3139, 3140], // Mercurial Scimitar, Quicksilver Sash
    &[3599, 3600], // Kalista's Black Spear, Kalista's Black Spear
    &[3802, 4635, 4636], // Lost Chapter, Leeching Leer, Night Harvester
    &[3803, 6657], // Catalyst of Aeons, Rod of Ages
];

/// The groups from bundle meta `item_groups` (`[[3033, 3036], ...]`), or the built-in ones.
pub fn groups(meta: Option<&str>) -> Vec<HashSet<i32>> {
    meta.and_then(|m| serde_json::from_str::<Vec<HashSet<i32>>>(m).ok())
        .filter(|g| !g.is_empty())
        .unwrap_or_else(|| GROUPS.iter().map(|g| g.iter().copied().collect()).collect())
}

/// `item` can't be bought next to something in `held`. A part of `item` itself is no problem:
/// it goes into it (a Last Whisper blocks Black Cleaver, not Lord Dominik's).
pub fn clashes<'a>(groups: &[HashSet<i32>], names: &Names, item: i32, held: impl IntoIterator<Item = &'a i32>) -> bool {
    held.into_iter().any(|&h| {
        h != item && groups.iter().any(|g| g.contains(&h) && g.contains(&item)) && !names.derives_from(item, &[h].into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_item_per_group() {
        let g = groups(None);
        let n = Names { item_from: [(3036, vec![3035])].into(), ..Default::default() };
        let clashes = |g: &[HashSet<i32>], i: i32, held: &[i32]| super::clashes(g, &n, i, held);
        assert!(clashes(&g, 3071, &[3035]) && !clashes(&g, 3036, &[3035]), "Last Whisper goes into Lord Dominik's only");
        assert!(clashes(&g, 3033, &[3036]), "Mortal Reminder next to Lord Dominik's");
        assert!(clashes(&g, 3100, &[6655, 3078]), "Lich Bane next to Trinity Force");
        assert!(!clashes(&g, 3036, &[3036]), "an item doesn't clash with itself");
        assert!(!clashes(&g, 3003, &[3042]), "a finished Muramana leaves room for another Tear item");
        let own = groups(Some("[[1,2]]"));
        assert!(clashes(&own, 1, &[2]) && !clashes(&own, 3033, &[3036]));
        assert_eq!(groups(Some("[]")).len(), g.len());
    }
}
