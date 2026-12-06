//! Fighting back: a player with no order who gets hit by a monster attacks it.
//!
//! "No order" means the player isn't walking, attacking, casting, walking up to something to
//! use it, or dodging. Windows freeze the game, so nobody is hit while one is open. The attack
//! is an ordinary `AttackIntent` (and the monster becomes the player's selection), so any new
//! order ends it the usual way: a click on the ground cancels it, a click on another monster
//! changes the target, a dodge cancels it. When the monster dies the player is idle again, and
//! the next monster to hit them is fought back too.
//!
//! It reads only hits and the player's state, so it works the same for mouse, keyboard and
//! controller players. Downed players (`Dead`) never fight back.

use bevy::prelude::*;

use crate::combat::api::{AttackOrder, Casting, Windup, can_hurt};
use crate::core::components::{Dead, Faction, Player};
use crate::core::messages::{AttackIntent, AttackTarget, DamageDealt, DamageKind};

use super::api::{Dodging, Selection};
use super::input::{PendingInteraction, is_creature};
use super::movement::WalkPath;

/// What a player is busy with, as far as fighting back cares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Busy {
    pub walking: bool,
    /// Ordered to attack, or in the middle of a swing.
    pub attacking: bool,
    pub casting: bool,
    /// Walking up to a chest, NPC or station to use it.
    pub interacting: bool,
    pub dodging: bool,
}

impl Busy {
    /// No order at all: fighting back may start.
    pub fn is_idle(&self) -> bool {
        !(self.walking || self.attacking || self.casting || self.interacting || self.dodging)
    }
}

/// Does this hit make a player fight back? Only real hits (an attack, a spell or a thrown
/// potion) from a monster the player can hurt. Poison and burning ticks don't count: the
/// monster that caused them may be far away or long gone.
pub fn provokes(kind: DamageKind, attacker: Option<Faction>) -> bool {
    let real_hit = matches!(
        kind,
        DamageKind::Attack | DamageKind::Ability | DamageKind::Thrown
    );
    let monster =
        is_creature(attacker.as_ref()) && attacker.is_some_and(|f| can_hurt(Faction::Player, f));
    real_hit && monster
}

/// Players hit this tick while idle attack whoever hit them (the first hit, if several).
///
/// Runs after combat in `FixedUpdate`, so it sees this tick's `DamageDealt`; the `AttackIntent`
/// it writes is turned into an order on the next tick.
#[allow(clippy::type_complexity)]
pub(super) fn fight_back(
    mut commands: Commands,
    mut hits: MessageReader<DamageDealt>,
    players: Query<
        (
            &WalkPath,
            Has<AttackOrder>,
            Has<Windup>,
            Has<Casting>,
            Has<PendingInteraction>,
            Has<Dodging>,
        ),
        (With<Player>, Without<Dead>),
    >,
    attackers: Query<Option<&Faction>, Without<Dead>>,
    mut attacks: MessageWriter<AttackIntent>,
) {
    let mut answered: Vec<Entity> = Vec::new();
    for hit in hits.read() {
        let (Some(source), player) = (hit.source, hit.target) else {
            continue;
        };
        if answered.contains(&player) {
            continue;
        }
        let Ok((path, ordered, winding_up, casting, interacting, dodging)) = players.get(player)
        else {
            continue; // not a player, or downed
        };
        let busy = Busy {
            walking: path.is_walking(),
            attacking: ordered || winding_up,
            casting,
            interacting,
            dodging,
        };
        // The attacker must still be there (alive) to be fought.
        let Ok(attacker) = attackers.get(source) else {
            continue;
        };
        if !busy.is_idle() || !provokes(hit.kind, attacker.copied()) {
            continue;
        }
        debug!("{player} fights back against {source}");
        attacks.write(AttackIntent {
            attacker: player,
            target: AttackTarget::Entity(source),
        });
        commands.entity(player).insert(Selection { target: source });
        answered.push(player);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_idle_player_fights_back() {
        assert!(Busy::default().is_idle());
        for busy in [
            Busy {
                walking: true,
                ..default()
            },
            Busy {
                attacking: true,
                ..default()
            },
            Busy {
                casting: true,
                ..default()
            },
            Busy {
                interacting: true,
                ..default()
            },
            Busy {
                dodging: true,
                ..default()
            },
        ] {
            assert!(!busy.is_idle(), "{busy:?}");
        }
    }

    #[test]
    fn only_real_hits_from_monsters_provoke() {
        let hostile = Some(Faction::Hostile);
        assert!(provokes(DamageKind::Attack, hostile));
        assert!(provokes(DamageKind::Ability, hostile));
        assert!(provokes(DamageKind::Thrown, hostile));
        // A poison tick isn't a hit.
        assert!(!provokes(DamageKind::Status, hostile));
        // Another player (friendly fire, if it ever happens), an NPC, or nobody.
        assert!(!provokes(DamageKind::Attack, Some(Faction::Player)));
        assert!(!provokes(DamageKind::Attack, Some(Faction::Neutral)));
        assert!(!provokes(DamageKind::Attack, None));
    }
}
