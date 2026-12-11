//! What a person does in a turn.
//!
//! Every turn a person is first moved by the walking step
//! ([`crate::motion`]) and then does what the state it is in says, which
//! may be to go into another state: [`crate::wild`] for wild men,
//! [`crate::followers`] for a tribe's people. See "People" in
//! `docs/original-engine.md`.

use pop_world::{BuildingKind, tally, 
    Aim, Entering, FULL_TURN, Motion, Order, Pass, Person, PersonKind, State, Thing, ThingClass,
    ThingId, Tribe, World, WorldPos,
};

use crate::{
    build, census, effects, fights, followers, groups, huts, motion, routes, souls, wild, wood,
};

/// Turns one who stopped to look up at a building laid out stands
/// looking.
const LOOKING_UP: i16 = 24;

/// The middle of the cell a place is in.
pub(crate) fn cell_middle(of: WorldPos) -> WorldPos {
    WorldPos::new((of.x & 0xfe00) | 0x100, (of.z & 0xfe00) | 0x100)
}

/// The state a kind of person is in when it has nothing else to be in.
///
/// During Armageddon (flag 2 of `0x89d17c`) a shaman's is the arena's,
/// state 39.
pub fn default_state(world: &World, kind: PersonKind) -> State {
    if world.armageddon.is_some() && kind == PersonKind::Shaman {
        return State::ARMAGEDDON;
    }
    match kind {
        PersonKind::Wild => State::ROAMING,
        PersonKind::AngelOfDeath => State(28),
        _ => State::UNDER_ORDERS,
    }
}

/// Whether a person is past saving (flag `0x100000`, set going into
/// states 2, 3, 27, 40, 42 and 44): a new order or finding its feet does not put
/// it in its default state again, nor does being scorched set it on
/// fire.
pub(crate) fn past_saving(state: State) -> bool {
    matches!(state.0, 2 | 3 | 27 | 40 | 42 | 44)
}

/// How many turns one struck by Lightning stands before it dies.
const STRUCK_FOR: u8 = 18;

/// Has one struck by Lightning die, after it has stood there a while (in
/// `0x4d32b0`; on its second turn it is shown so, `0x4d4040`).
fn struck(thing: &mut Thing) -> Option<State> {
    let person = thing.person.as_mut()?;
    person.stage += 1;
    (person.stage == STRUCK_FOR).then_some(State::DYING)
}

/// Strikes a person down with Lightning of a tribe's: its life is gone,
/// it is noted as the tribe's kill (`0x4da0d0`), and unless it is past
/// saving already, it is struck (state 44).
pub fn strike_down(world: &mut World, id: ThingId, by: Option<Tribe>) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    let Some(person) = thing.person.as_mut() else {
        return;
    };
    person.life = 0;
    if thing.tribe.is_some() && by.is_some() {
        person.killer = by;
    }
    if !past_saving(person.state) {
        enter(world, &mut thing, State::STRUCK);
    }
    world.things.put_back(thing);
}

/// Takes a person through one turn. Its age has been counted up for the
/// turn already.
pub fn update(world: &mut World, id: ThingId) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    // A firewarrior's wait to shoot again runs down; its last turn only
    // on every fourth (`0x4d42a0`).
    if kind == PersonKind::Firewarrior
        && let Some(person) = thing.person.as_mut()
    {
        match person.reload {
            0 => {}
            1 if thing.age & 3 != 0 => {}
            1 => person.reload = 0,
            _ => person.reload -= 1,
        }
    }
    fights::forget_attackers(&mut thing);
    // Jolted, or off its feet, it forgets what it knew of going round
    // things (`0x4eefd0`).
    if let Some(motion) = thing.motion.as_mut()
        && (motion.jolted() || motion.lost_footing)
    {
        settle(motion);
    }
    // A new order has it drop what it was doing.
    if thing
        .person
        .is_some_and(|person| person.new_order && !past_saving(person.state))
    {
        if let Some(motion) = thing.motion.as_mut() {
            settle(motion);
        }
        enter(world, &mut thing, default_state(world, kind));
        if let Some(person) = thing.person.as_mut() {
            person.new_order = false;
        }
    }
    // A fidget over, it is shown as before.
    if let Some(person) = thing.person.as_mut()
        && person.fidgeting != 0
    {
        person.fidgeting -= 1;
        if person.fidgeting == 0 {
            fights::pose(&mut thing);
        }
    }
    // The route it had ended short of where it is going: it asks for
    // another from where it is now.
    if let Some(motion) = thing.motion.as_mut()
        && motion.asks_again
    {
        motion.asks_again = false;
        if let (Aim::Point(_), Some(person)) = (motion.aim, thing.person) {
            go_to(world, &mut thing, person.goal);
        }
    }
    // Jolted where the ground is too steep to stand, it loses its footing
    // (`0x4e9050`). That asks of the ground alone: a building there is no
    // matter.
    if let Some(motion) = thing.motion.as_mut()
        && motion.jolted()
        && world.land.is_too_steep(thing.pos, Pass::ANY)
    {
        motion.lost_footing = true;
    }
    if !thing.motion.is_some_and(|motion| motion.held) {
        let pass = pass(world, &thing);
        let way_out = build::way_out(world, &thing, pass);
        let among = thing.motion.is_some_and(|motion| motion.among);
        let pace = match thing.class {
            ThingClass::Person(kind) => world.rules.pace[kind as usize],
            _ => 0,
        };
        let moved = motion::advance(
            &mut thing,
            &world.land,
            pace,
            Pass { among, ..pass },
            way_out,
        );
        if let Some(rising) = moved.took_off {
            took_off(world, &thing, rising);
        }
        if let Some(landing) = moved.landed {
            came_down(world, &mut thing, landing);
        }
        let found_feet = moved.found_feet;
        let turned_on = found_feet && thing.person.is_some_and(|person| person.turned_on);
        // On its feet again after a fall, it starts afresh; but one that
        // turned on its shooter shoots back if it may, and otherwise goes
        // on as it was (`0x4e9160`).
        if turned_on {
            fights::found_feet_turned_on(world, &mut thing);
        } else if found_feet
            && thing
                .person
                .is_some_and(|person| !past_saving(person.state))
        {
            if let Some(motion) = thing.motion.as_mut() {
                settle(motion);
                motion.among = false;
            }
            // It is moved only afterwards (`0x4e76d0`): what the state
            // sets out from is where it was. (So it is of one that came
            // down from the air; one only thrown about on the ground is
            // seen to set out from where it comes to, which nothing yet
            // explains.)
            let now = thing.pos;
            if let Some(before) = world.things.get(id)
                && before.motion.is_some_and(|motion| motion.airborne)
            {
                thing.pos = before.pos;
            }
            enter(world, &mut thing, default_state(world, kind));
            thing.pos = now;
        }
        routes::follow(world, &mut thing);
    }
    // One that has come out of a building stands on the ground again,
    // moving or not (`0x4e6d00`).
    let out_of_doors = thing
        .person
        .is_some_and(|person| !person.inside && person.vehicle.is_none());
    if out_of_doors
        || world
            .things
            .get(id)
            .is_some_and(|before| before.pos != thing.pos)
    {
        step_down(world, &mut thing);
    }
    // Whoever looks through the cells this turn finds it where it is.
    world.things.move_to(id, thing.pos);
    if kind == PersonKind::Shaman {
        followers::draw_a_look(world, &thing);
    }
    // A firewarrior that turned on its shooter forgets it once it is
    // gone (`0x4d32b0`).
    if let Some(person) = thing.person.as_mut()
        && person.turned_on
        && person
            .target
            .is_none_or(|by| world.things.get(by).is_none())
    {
        person.target = None;
        person.turned_on = false;
    }
    // A spy's disguise takes a turn more to put on (`0x4d32b0`).
    if kind == PersonKind::Spy
        && let Some(person) = thing.person.as_mut()
        && person.disguise & DISGUISE_DELAY != 0
    {
        person.disguise -= 1;
    }
    let next = match thing.person.map(|person| person.state) {
        Some(State::DYING) => {
            if die(world, &mut thing) {
                return;
            }
            None
        }
        Some(
            State::WAITING | State::STROLLING | State::STARING | State::LOOKING_UP | State::TO_TASK,
        ) => anyones(world, &mut thing),
        Some(State::WHIRLED) => crate::whirlwind::whirled(world, &mut thing),
        Some(State::DROWNING) => drown(world, &mut thing),
        // Sunk into a swamp, it turns to its player and dies
        // (`0x4d3884`, `0x4eec80`).
        Some(State::SWAMPED) => {
            crate::build::face_the_player(world, &mut thing);
            Some(State::DYING)
        }
        Some(State::STUNG) => crate::swarm::stung(world, &mut thing),
        Some(State::FLYING) => {
            if crate::angel::turn(world, &mut thing) {
                return;
            }
            None
        }
        Some(State::ARMAGEDDON) => {
            crate::armageddon::person_turn(world, &mut thing);
            None
        }
        Some(State::BURNING) => crate::fire::on_fire(world, &mut thing),
        Some(State::CARRIED) => crate::angel::carried(world, &mut thing),
        Some(State::CELEBRATING) => {
            crate::celebrate::turn(world, &mut thing);
            None
        }
        Some(State::STRUCK) => struck(&mut thing),
        Some(crate::prison::HELD) => crate::prison::turn(world, &mut thing),
        Some(State::SHOOTING_BACK) => fights::shoot_back(world, &mut thing),
        Some(crate::preach::LISTENING) => match crate::listeners::turn(world, &mut thing) {
            crate::listeners::Listened::On => None,
            crate::listeners::Listened::Into(state) => Some(state),
            crate::listeners::Listened::Gone => {
                world.things.put_back(thing);
                remove(world, id);
                return;
            }
        },
        Some(wild::WON_OVER) if kind == PersonKind::Wild => {
            if let Some(tribe) = crate::convert::won_over(&mut thing) {
                world.things.put_back(thing);
                crate::convert::convert(world, id, tribe);
                return;
            }
            None
        }
        _ if kind == PersonKind::Wild => wild::turn(world, &mut thing),
        _ => followers::turn(world, &mut thing),
    };
    if let Some(state) = next {
        enter(world, &mut thing, state);
    }
    if let Some(state) = live(world, &mut thing) {
        enter(world, &mut thing, state);
    }
    fights::watch(world, &mut thing);
    followers::look_for_work(world, &mut thing);
    crate::lookout::seen(world, &mut thing);
    crate::armageddon::thrown_out(world, &mut thing);
    if thing.tribe.is_some() && thing.person.is_some_and(|person| person.burning != 0) {
        effects::smoulder(world, &mut thing);
    }
    if crate::hypnotise::wear_off(world, &mut thing) {
        let id = thing.id;
        world.things.put_back(thing);
        world.things.remove(id);
        return;
    }
    crate::charms::fade(world, &mut thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.shaken = false;
        motion.thrown = false;
    }
    world.things.put_back(thing);
}

/// Makes a person of a tribe's at a place, facing a way, as a hut makes a
/// brave (`0x4ed8a0`, set up by `0x4d23d0` and `0x4d5920`). It draws the
/// way it will turn to face and its life, and goes into its kind's
/// default state, which for a follower draws nothing more. Where it means
/// to rest is the middle of its cell, or of the yard's if a building
/// stands there. It is counted in its tribe at once.
pub fn make(
    world: &mut World,
    kind: PersonKind,
    tribe: Tribe,
    at: WorldPos,
    angle: i32,
) -> Option<ThingId> {
    make_for(world, kind, Some(tribe), at, angle)
}

/// Makes a person as [`make`] does, of a tribe's or, for a wild man, of
/// nobody's.
pub fn make_for(
    world: &mut World,
    kind: PersonKind,
    tribe: Option<Tribe>,
    at: WorldPos,
    angle: i32,
) -> Option<ThingId> {
    let rest = cell_middle(huts::rest_at(world, at));
    let height = world.land.height_at(at);
    let thing = world.things.make(ThingClass::Person(kind), tribe, at)?;
    let id = thing.id;
    thing.angle = angle;
    thing.height = height;
    let facing = (world.random.next() & (FULL_TURN as u32 - 1)) as i32;
    let (life, most_life) = world.rules.roll_life(kind, &mut world.random);
    let thing = world.things.get_mut(id)?;
    thing.motion = Some(Motion {
        aim: Aim::Facing(facing),
        re_aim: true,
        ..Motion::standing(angle, at)
    });
    thing.person = Some(Person {
        goal: rest,
        rest,
        life,
        most_life,
        ..Person::default()
    });
    let mut thing = thing.clone();
    enter(world, &mut thing, default_state(world, kind));
    // A wild man draws how long until he makes for a tree, and for water
    // (`0x4d23d0`).
    if kind == PersonKind::Wild
        && let Some(person) = thing.person.as_mut()
    {
        person.until_tree =
            pop_world::person::wait(&mut world.random, pop_world::person::TREE_WAIT);
        person.until_water =
            pop_world::person::wait(&mut world.random, pop_world::person::WATER_WAIT);
    }
    // A spy looks like one of its own (`0x4d23d0`). (It is also flagged
    // `0x20` of `0x10`: not ported.)
    if kind == PersonKind::Spy
        && let (Some(tribe), Some(person)) = (tribe, thing.person.as_mut())
    {
        person.disguise = (tribe.index() as u8) << 6;
    }
    if kind == PersonKind::AngelOfDeath {
        crate::angel::set_up(world, &mut thing);
    } else if let Some(tribe) = tribe {
        census::born(world, tribe, kind);
    }
    world.things.put_back(thing);
    Some(id)
}

/// Has a person die: it goes into state 3 at once, there and then, which
/// stops it where it stands. It is gone on its next turn.
pub fn kill(world: &mut World, id: ThingId) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    enter(world, &mut thing, State::DYING);
    world.things.put_back(thing);
}

/// The bits of a spy's disguise that count down the turns until it is
/// on.
pub(crate) const DISGUISE_DELAY: u8 = 0x3f;

/// A spy disguises itself as one of a tribe (order kind 16, `0x4de760`):
/// it looks like one of its own until the delay (`SPY_DISGUISE_DELAY`,
/// up to 63) has counted down.
pub(crate) fn disguise(world: &World, thing: &mut Thing, tribe: u8) {
    let delay = world
        .rules
        .spy_disguise_delay
        .clamp(0, DISGUISE_DELAY as i32) as u8;
    if let Some(person) = thing.person.as_mut() {
        person.disguise = tribe << 6 | delay;
    }
}

/// Whether a spy looks like one of a tribe's (`0x4de7b0`): with its
/// disguise on, of the tribe it wears; still putting it on, of its own.
/// Nobody else looks like anyone.
pub(crate) fn looks_like(thing: &Thing, tribe: Tribe) -> bool {
    if thing.class != ThingClass::Person(PersonKind::Spy) {
        return false;
    }
    thing.person.is_some_and(|person| {
        if person.disguise & DISGUISE_DELAY != 0 {
            thing.tribe == Some(tribe)
        } else {
            (person.disguise >> 6) as usize == tribe.index()
        }
    })
}

/// Whether a spy's disguise keeps one from taking another for an enemy:
/// the other looks like one of its own, or it looks like one of the
/// other's.
pub(crate) fn passes(one: &Thing, other: &Thing) -> bool {
    one.tribe.is_some_and(|tribe| looks_like(other, tribe))
        || other.tribe.is_some_and(|tribe| looks_like(one, tribe))
}

/// A spy loses its disguise (`0x4de7f0`): it is its own tribe's again,
/// with nothing to wait for.
pub(crate) fn unmask(thing: &mut Thing) {
    if thing.class == ThingClass::Person(PersonKind::Spy)
        && let (Some(tribe), Some(person)) = (thing.tribe, thing.person.as_mut())
    {
        person.disguise = (tribe.index() as u8) << 6;
    }
}

/// How fast one off its feet comes down hard enough to be hurt, and by
/// how much.
const HARD_LANDING: i32 = 200;
const FALL_HURT: i32 = 700;

/// How fast one comes down to be heard landing, and how fast one is to
/// rise as it leaves the ground to be heard.
const HEARD_LANDING: i32 = 100;
const HEARD_RISING: i32 = 0x5a;
/// The sounds of one coming down hard, and of the shaman; of one thrown
/// up, and of the player's shaman and another's leaving the ground.
const LANDING: u16 = 9;
const SHAMAN_LANDING: u16 = 0x1b;
const THROWN_UP: u16 = 0xc4;
const SHAMAN_THROWN_UP: (u16, u16) = (0x1a, 0x89);

/// A person leaves the ground (`0x4e6d00`, flag `0x400` of `0x10` newly
/// set): the shaman is heard, and anyone else rising faster than
/// [`HEARD_RISING`] as the turn began.
fn took_off(world: &mut World, thing: &Thing, rising: i32) {
    match (thing.class, thing.tribe) {
        (ThingClass::Person(PersonKind::Shaman), Some(tribe)) => {
            crate::sounds::voice(world, thing.pos, tribe, SHAMAN_THROWN_UP);
        }
        _ if rising > HEARD_RISING => crate::sounds::at(world, thing.pos, THROWN_UP),
        _ => {}
    }
}

/// A person comes down from the air (`0x4e6d00`): dust rises where it
/// lands, and one off its feet that comes down hard on the land is hurt.
/// Coming down on the land at [`HEARD_LANDING`] or more, one still alive
/// is heard (but for the wild).
fn came_down(world: &mut World, thing: &mut Thing, landing: motion::Landing) {
    let (cx, cz) = landing.at.cell();
    if landing.falling >= HEARD_LANDING && !world.land.is_sea(cx as i32, cz as i32) {
        if landing.falling >= HARD_LANDING {
            crate::melee::hurt(&world.rules, thing, None, FALL_HURT, false);
        }
        let sound = match thing.class {
            ThingClass::Person(PersonKind::Shaman) => Some(SHAMAN_LANDING),
            ThingClass::Person(PersonKind::Wild) => None,
            _ => Some(LANDING),
        };
        if let Some(sound) = sound
            && thing.person.is_some_and(|person| person.life >= 1)
        {
            crate::sounds::at(world, thing.pos, sound);
        }
    }
    effects::landing_dust(world, thing.tribe, landing.at, landing.height);
}

/// Whether a person in a state looks to its life (not flag 1 of the
/// state's row at `0x5a6f79`): not drowning or dying, and so on.
fn looks_to_life(state: State) -> bool {
    !matches!(state.0, 2 | 3 | 22 | 24 | 27 | 28 | 37 | 40 | 42 | 44)
}

/// The cry of one dying.
const DIES: u16 = 0x10;

/// The sound of one going under the water (as it goes into state 2,
/// `0x4d2740`).
const DROWNING: u16 = 0x11;

/// How far one drowning drifts in a turn.
const DRIFTS: i32 = 0x28;
/// How fast one drowning sinks, and how deep it sinks before it dies
/// (`0x06` and `0x08` of its kind's row in the people table at
/// `0x5a7064`; the same for every kind).
const SINKS_BY: i16 = 16;
const DROWNED_AT: i16 = -256;

/// A turn of one drowning (state 2, `0x4d5b60`). It turns to its tribe's
/// player (`0x4eec80`; one of no tribe to the way it faces), and drifts
/// out to sea: from a shore cell the way from the land out over the
/// water, from any other away from where it turns to (`0x465580`). Come
/// to ground, by the cell as it was last set up, it stands up in its
/// kind's default state; else it sinks, and once deep enough it dies
/// (`0x4ef140`).
fn drown(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    build::face_the_player(world, thing);
    let aim = match thing.motion.map(|motion| motion.aim) {
        Some(Aim::Facing(angle)) => angle,
        _ => thing.angle,
    };
    let (cx, cz) = thing.pos.cell();
    let way = match world.land.set_up_shore(cx as i32, cz as i32) {
        Some(shore) => shore.towards_water,
        None => (aim + 0x400) & 0x7ff,
    };
    thing.pos = crate::angel::along(thing.pos, way, DRIFTS);
    if world.land.is_set_up_ground(thing.pos) {
        return Some(default_state(world, kind));
    }
    thing.height -= SINKS_BY;
    (thing.height <= DROWNED_AT).then_some(State::DYING)
}

/// Whether a person drowns (`0x4eeff0`): on its feet, no higher than the
/// ground, where there is no ground to stand on by the cell as it was
/// last set up (`0x44f980`). But for the wild and angels (whose flag
/// `0x800000` of `0x10` is cleared as they are made, `0x4d23d0`), one in
/// a vehicle is spared, and so is one just out of one on a cell of the
/// shore (flag `0x3c` of its kind's row at `0x5aa328`); standing on the
/// ground, it is no longer just out of one.
fn drowns(world: &World, thing: &mut Thing) -> bool {
    let ThingClass::Person(kind) = thing.class else {
        return false;
    };
    if thing.motion.is_none_or(|motion| motion.lost_footing)
        || thing.height > world.land.height_at(thing.pos)
    {
        return false;
    }
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    if world.land.is_set_up_ground(thing.pos) {
        person.out_of_vehicle = false;
        return false;
    }
    if matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath) {
        return true;
    }
    let (cx, cz) = thing.pos.cell();
    let shore = !matches!(world.land.land_corners(cx as i32, cz as i32), 0 | 4);
    person.vehicle.is_none() && !(shore && person.out_of_vehicle)
}

/// A person looks to its life (`0x4d43a0`): in the sea it drowns (state
/// 2, which stops it and makes a splash, type 7 model `0x41`, there for
/// 16 turns); then, unless it is off its feet, with no life left it
/// dies, and every eighth turn of the game one of a kind that heals gets
/// some back. Scorched, it catches fire. Gives the state it goes into
/// after that. (The original also notes when it is weak.)
fn live(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    if !looks_to_life(thing.person?.state) {
        return None;
    }
    if drowns(world, &mut *thing) {
        enter(world, thing, State::DROWNING);
        crate::sounds::at(world, thing.pos, DROWNING);
        if let Some(motion) = thing.motion.as_mut() {
            motion.speed = 0;
            motion.sinks = true;
        }
        effects::splash(world, thing.tribe, (thing.pos, thing.height));
    }
    if thing.motion.is_some_and(|motion| motion.lost_footing) {
        return None;
    }
    let person = thing.person.as_mut()?;
    if person.life <= 0 {
        return Some(State::DYING);
    }
    // The world's turn (`0x89d188`) is counted before the things take
    // theirs.
    let turn = world.tick + 1;
    if kind.life_varies() && turn & 7 == 0 && person.life < person.most_life {
        person.life += world.rules.heals[kind as usize] as i16;
    }
    // Scorched, it catches fire, unless it is on fire already or past
    // saving.
    let motion = thing.motion.as_mut()?;
    let state = thing.person?.state;
    if std::mem::take(&mut motion.scorched) && state != State::BURNING && !past_saving(state) {
        return Some(State::BURNING);
    }
    None
}

/// A turn of dying (state 3, `0x4d5cf0`): the stage counts down first,
/// then the person is gone and its soul rises where it was. Gives whether
/// it is gone.
fn die(world: &mut World, thing: &mut Thing) -> bool {
    let Some(person) = thing.person.as_mut() else {
        return false;
    };
    if person.stage > 0 {
        person.stage -= 1;
        return false;
    }
    let returns = thing.class != ThingClass::Person(PersonKind::Shaman)
        || thing.tribe.is_none_or(|tribe| may_return(world, tribe));
    if returns {
        souls::rise(world, thing);
    }
    tally_death(world, thing);
    if thing.class == ThingClass::Person(PersonKind::Shaman)
        && let Some(tribe) = thing.tribe
    {
        crate::mana::shaman_died(world, tribe, thing.person.and_then(|it| it.killer));
    }
    // The route it was walking is given up (`0x4ea460`, as for anyone
    // removed).
    if let Some(motion) = thing.motion.as_mut()
        && motion.route != 0
    {
        world.routes.leave(motion.route);
        motion.route = 0;
    }
    crate::guard::let_go(world, thing);
    forget_shaman(world, thing);
    census::removed(world, thing);
    world.things.remove(thing.id);
    true
}

/// Whether a tribe's shaman, dying, is to come back (in `0x4d5cf0`). In
/// a game of several players where her lives were limited, this death is
/// one of them; the last has the tribe's stones sink and the cells about
/// its site be nobody's.
fn may_return(world: &mut World, tribe: Tribe) -> bool {
    let several = world.several_players;
    let state = &mut world.tribes[tribe.index()];
    if state.forsaken() {
        return false;
    }
    if !several || state.lives == 0 {
        return true;
    }
    state.lives -= 1;
    if state.lives != 0 {
        return true;
    }
    state.no_return = true;
    let site = state.site;
    crate::armageddon::sink(world, tribe);
    crate::site::mark(&mut world.land, site, None);
    false
}

/// Counts a death for the tribe it was of and the one that killed it
/// (in `0x4d5cf0`).
fn tally_death(world: &mut World, thing: &Thing) {
    let killer = thing.person.and_then(|person| person.killer);
    let (lost, killed) = if thing.class == ThingClass::Person(PersonKind::Shaman) {
        (tally::SHAMAN_DEATHS, tally::SHAMAN_KILLS)
    } else {
        (tally::FOLLOWERS_LOST, tally::FOLLOWERS_KILLED)
    };
    if let Some(tribe) = thing.tribe {
        world.tallies[tribe.index()][lost] += 1;
        if let Some(killer) = killer {
            world.tallies[killer.index()][killed] += 1;
        }
    }
}

/// One who moves, or is out of doors, stands on the ground, unless on the
/// cells of a building that keeps people up: a boat or balloon hut
/// (`0x4e6d00`, by the word at `0x5a724e` of the building's row). One let
/// out of a building keeps its place up there until its own turn.
fn step_down(world: &World, thing: &mut Thing) {
    let (cx, cz) = thing.pos.cell();
    let kept = world
        .land
        .built(cx as i32, cz as i32)
        .and_then(|built| world.things.get(built.building))
        .is_some_and(|building| {
            matches!(
                building.class,
                ThingClass::Building(BuildingKind::BoatHut | BuildingKind::BalloonHut)
            )
        });
    if !kept && let Some(person) = thing.person.as_mut() {
        person.perch = 0;
    }
}

/// A person is removed (`0x4d4b50`): its route is given up (`0x4ea460`),
/// it lets go of its orders (see [`crate::guard::let_go`]) and is counted
/// out (see [`census::removed`]). (What
/// else it lets go of, the building it was going into and its line among
/// them, is not ported.)
pub(crate) fn remove(world: &mut World, id: ThingId) {
    let Some(thing) = world.things.get(id).cloned() else {
        return;
    };
    if let Some(motion) = thing.motion
        && motion.route != 0
    {
        world.routes.leave(motion.route);
    }
    crate::guard::let_go(world, &thing);
    forget_shaman(world, &thing);
    census::removed(world, &thing);
    world.things.remove(id);
}

/// A shaman removed leaves her tribe without one (`0x4d4cde`), whoever
/// its shaman was.
fn forget_shaman(world: &mut World, thing: &Thing) {
    if thing.class == ThingClass::Person(PersonKind::Shaman)
        && let Some(tribe) = thing.tribe
    {
        world.tribes[tribe.index()].shaman = None;
    }
}

/// Gives a person an order from its player. It drops what it was doing
/// for it there and then, not on its next turn.
pub fn give_order(world: &mut World, id: ThingId, order: Order) {
    order_now(world, id, &[order], true);
}

/// Gives a person an order from someone of its tribe, as one who clears
/// the ground for a building sends those standing there off. The same as
/// from its player, but it remembers the state it was in.
pub(crate) fn send(world: &mut World, id: ThingId, order: Order) {
    order_now(world, id, &[order], false);
}

/// The same with orders one after another in its queue, all of them
/// queued before the first is begun (`0x4359b0`).
pub(crate) fn send_all(world: &mut World, id: ThingId, orders: &[Order]) {
    order_now(world, id, orders, false);
}

/// Adds an order to a person's queue from its player (`0x58` to `0x5e`):
/// it keeps the orders it has, and is put in its default state there and
/// then, as with any order from its player.
pub fn queue_order(world: &mut World, id: ThingId, order: Order) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    person.append(crate::dismantle::meant(world, order));
    settle(motion);
    let default = default_state(world, kind);
    enter(world, &mut thing, default);
    if let Some(person) = thing.person.as_mut()
        && person.state == default
    {
        person.came_from = State::NONE;
    }
    world.things.put_back(thing);
}

/// Takes a person's orders away for one other, which it turns to when its
/// turn comes: it is not put in a state there and then, as one sent is
/// (`0x436ca0`, `0x436d00`).
pub(crate) fn swap_orders(world: &mut World, id: ThingId, order: Order) {
    let Some(had) = world.things.get(id).cloned() else {
        return;
    };
    crate::escort::dropped(world, &had);
    let Some(thing) = world.things.get_mut(id) else {
        return;
    };
    groups::leave(thing, &world.rules, &mut world.random);
    if let Some(person) = thing.person.as_mut() {
        person.give(order);
        person.new_order = true;
    }
}

/// Sends several the same orders. The original's order is one record that
/// all of them hold, so a guard post made for one is the others' too.
pub(crate) fn send_each(world: &mut World, ids: Vec<ThingId>, orders: &[Order]) {
    let mut orders = orders.to_vec();
    for id in ids {
        send_all(world, id, &orders);
        let Some(person) = world.things.get(id).and_then(|thing| thing.person) else {
            continue;
        };
        for order in &mut orders {
            if let Order::Guard { cell, post, .. } = order
                && post.is_none()
            {
                *post = person.orders.iter().flatten().find_map(|held| match held {
                    Order::Guard {
                        cell: held_cell,
                        post,
                        ..
                    } if held_cell == cell => *post,
                    _ => None,
                });
            }
        }
    }
}

fn order_now(world: &mut World, id: ThingId, orders: &[Order], from_player: bool) {
    // One to go into or build a building to be dismantled is one to
    // dismantle it.
    let orders: Vec<Order> = orders
        .iter()
        .map(|&order| crate::dismantle::meant(world, order))
        .collect();
    let Some((&order, rest)) = orders.split_first() else {
        return;
    };
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    // The order it had is taken away, and with it the group it walked
    // in for it.
    groups::leave(&mut thing, &world.rules, &mut world.random);
    crate::escort::dropped(world, &thing);
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    person.give(order);
    for (place, &order) in rest.iter().enumerate() {
        person.queue(person.at as usize + 1 + place, order);
    }
    // From its player, one in a fight or a melee keeps at it with the
    // order given (`0x444f60`).
    if from_player && matches!(person.state, State::MELEE | State::FIGHTING) {
        // It has the order and has not begun it.
        person.unbegun = true;
        world.things.put_back(thing);
        return;
    }
    settle(motion);
    // From its player it comes from no state (`0x44514a`); one that goes
    // straight on from its default state to another comes from that.
    let default = default_state(world, kind);
    enter(world, &mut thing, default);
    if from_player
        && let Some(person) = thing.person.as_mut()
        && person.state == default
    {
        person.came_from = State::NONE;
    }
    world.things.put_back(thing);
}

/// A turn in one of the states that any kind of person can be in. Gives
/// the state it is to go into next, if this one has run its course.
fn anyones(world: &mut World, thing: &mut Thing) -> Option<State> {
    let ThingClass::Person(kind) = thing.class else {
        return None;
    };
    let home = default_state(world, kind);
    let jolted = thing.motion?.jolted();
    match thing.person?.state {
        State::WAITING => {
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown <= 0 || jolted).then_some(home)
        }
        State::STROLLING => {
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            if person.countdown < 0 {
                person.countdown = (world.random.next() & 0x3f) as i16 + 0x20;
                face(thing.motion.as_mut()?, (world.random.next() & 0x7ff) as i32);
            }
            None
        }
        State::STARING => {
            // What it was staring at may be gone.
            let Some(target) = thing.person?.target.and_then(|at| world.things.get(at)) else {
                return Some(home);
            };
            let (dx, dz) = thing.pos.delta_to(target.pos);
            face(thing.motion.as_mut()?, motion::bearing(dx, dz));
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown <= 0 || jolted).then_some(home)
        }
        State::LOOKING_UP => {
            let person = thing.person.as_mut()?;
            person.countdown -= 1;
            (person.countdown <= 0).then_some(home)
        }
        State::TO_TASK => {
            crate::tasks::wait(world, thing);
            None
        }
        _ => None,
    }
}

/// Puts a person into a state. Whatever it was doing about its facing and
/// stopping is forgotten, it draws a new speed (but for the few states
/// that keep the old), and the state sets up what it needs. The state's
/// first stage is left to set itself up on the person's next turn in it.
pub fn enter(world: &mut World, thing: &mut Thing, state: State) {
    enter_drawn(world, thing, state, true);
}

/// Puts a person into a state as [`enter`] does, but with a new speed
/// only if `draw`: otherwise the speed it has was drawn for the state
/// already.
pub(crate) fn enter_drawn(world: &mut World, thing: &mut Thing, state: State, draw: bool) {
    let (land, rules, random) = (&world.land, &world.rules, &mut world.random);
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    person.came_from = person.state;
    person.state = state;
    if person.came_from != state && person.came_from.watches_on_leaving() {
        person.watch_now = true;
    }
    // Out of waiting for a task, it is no longer picked (`0x445750`).
    if person.came_from == State::TO_TASK {
        thing.selected = false;
    }
    // A preacher is no longer heard (bit 6 of `0x76`, which going into
    // any state clears, `0x4d282a`).
    person.preach.heard = false;
    // Whatever group it walked in will find that it has gone.
    person.in_group = false;
    // Nor is it kept to its feet, until an order says so again.
    person.keeps_to_foot = false;
    // Nor is it at shooting (`0x4d2740`).
    person.shooting = false;
    motion.facing_held = false;
    motion.slows_to_stop = false;
    motion.turns_at_once = false;
    motion.faces_backwards = false;
    motion.finds_way = false;
    motion.sinks = false;
    // It may go into no building until something says otherwise.
    motion.entering = Entering::No;
    if draw && !state.keeps_speed() {
        motion.speed = rules.roll_speed_for(kind, person.bloodlust != 0, random);
    }
    person.entered = true;
    person.stage = 0;
    person.countdown = 0;
    person.idle = 0;
    // With its work it forgets the fight it was in (`0x4a3940`).
    if !state.keeps_work() {
        person.work = None;
        person.fight = None;
    }
    match state {
        State::WAITING => {
            motion.speed = 0;
            person.countdown = (random.next() % 50) as i16 + 50;
        }
        State::STROLLING => {
            person.countdown = (random.next() & 0x3f) as i16 + 0x20;
            face(&mut motion, (random.next() & 0x7ff) as i32);
        }
        State::TO_TREE => {
            settle(&mut motion);
            person.target = None;
            person.countdown = wild::PATIENCE;
        }
        State::TO_WATER => {
            settle(&mut motion);
            person.countdown = wild::PATIENCE;
        }
        State::ROAMING => person.target = None,
        State::AT_TREE => {
            motion.speed = 0;
            person.countdown = (random.next() % 50) as i16 + 50;
        }
        State::AT_WATER => {
            motion.speed = 0;
            person.stage = wild::FIRST_SPLASH;
            person.countdown = (random.next() % 50) as i16 + 50;
            // Turned at once to look out over the water. (Where there is
            // no shore the original turns it to a direction that is none.)
            let (cx, cz) = ((thing.pos.x >> 9) as i32, (thing.pos.z >> 9) as i32);
            if let Some(shore) = land.shore(cx, cz) {
                if let Aim::Facing(_) = motion.aim {
                    motion.aim = Aim::Facing(shore.towards_water);
                }
                motion.heading = shore.towards_water;
                thing.angle = shore.towards_water;
            }
        }
        State::STARING => {
            motion.speed = 0;
            person.countdown = (random.next() % 100) as i16 + 100;
        }
        // Dying (`0x4d5c70`), it cries out: a shaman's voice is her own
        // player's or another's (`0xf`, `0x88`).
        State::DYING => {
            motion.speed = 0;
            person.life = 0;
            person.target = None;
            match (kind, thing.tribe) {
                (PersonKind::Shaman, Some(tribe)) => {
                    crate::sounds::voice(world, thing.pos, tribe, (0xf, 0x88));
                }
                _ => crate::sounds::at(world, thing.pos, DIES),
            }
        }
        State::STRUCK => motion.speed = 0,
        // Having found no way (`0x4d9580`), it stops; out of Armageddon,
        // within two turns of its player's last telling its people to
        // walk, the player is told so (`0xe1`, of the shaman `0xe2`).
        crate::stuck::STUCK => {
            motion.speed = 0;
            if let Some(tribe) = thing.tribe
                && world.armageddon.is_none()
                && world.walked_at[tribe.index()]
                    .is_some_and(|at| world.tick.saturating_sub(at) <= 2)
            {
                let sound = if thing.class == ThingClass::Person(PersonKind::Shaman) {
                    0xe2
                } else {
                    0xe1
                };
                crate::sounds::to_its_player_everywhere(world, tribe, sound);
            }
        }
        // Caught up in a whirlwind (`0x4d2740`): it stops, is off the
        // ground and kept where the whirlwind puts it, and is a little way
        // round in it already.
        State::WHIRLED => {
            motion.speed = 0;
            motion.airborne = true;
            motion.held = true;
            person.stage = (random.next() & 7) as u8;
        }
        State::LOOKING_UP => {
            motion.speed = 0;
            person.countdown = LOOKING_UP;
        }
        // Taken in the angel of death's claws (`0x4e05e0`): it stops, off
        // its feet and off the ground, and is kept where the angel holds
        // it. (Taken from a building or a vehicle: not ported.)
        State::CARRIED => {
            motion.speed = 0;
            motion.held = true;
            motion.lost_footing = true;
            motion.airborne = true;
        }
        // Told to cast, a new order is no longer waiting.
        State::TO_CAST => person.new_order = false,
        _ => {}
    }
    thing.person = Some(person);
    thing.motion = Some(motion);
    // It turns there and then to the player at this machine.
    if state == State::LOOKING_UP {
        let player = build::the_player(world, Tribe::Blue);
        build::turn_to(thing, player);
    }
    // The tree takes a blow, which costs it a little of its wood.
    if state == State::AT_TREE
        && let Some(tree) = person.target
    {
        wood::change(world, tree, -1);
    }
    if state == State::CASTING {
        crate::spells::begin_casting(thing);
    }
    if state == State::STUNG {
        crate::swarm::begin_stung(world, thing);
    }
    if state == State::FLYING {
        crate::angel::begin(&world.rules, thing);
    }
    if state == State::ARMAGEDDON {
        crate::armageddon::begin(world, thing);
    }
    if state == State::CELEBRATING {
        crate::celebrate::begin(world, thing);
    }
    if state == State::TO_TASK {
        // It is no longer being trained.
        if let Some(person) = thing.person.as_mut() {
            person.in_training = false;
        }
        crate::tasks::begin_waiting(world, thing);
    }
    if state == State::BURNING {
        crate::fire::catch_fire(world, thing);
    }
    if state == crate::preach::LISTENING {
        crate::listeners::begin(world, thing);
    }
    followers::leave_spot(world, thing, state);
    let next = followers::begin(world, thing, state);
    if let Some(tribe) = thing.tribe {
        crate::last_stand::changed(world, tribe, state);
    }
    fights::pose(thing);
    // A state may send it straight on to another.
    if let Some(next) = next {
        enter(world, thing, next);
    }
}

/// Has a person turn to a direction, where it stands or as it walks.
pub(crate) fn face(motion: &mut Motion, angle: i32) {
    motion.aim = Aim::Facing(angle);
    motion.re_aim = true;
}

/// Sends a person to a place, and has it steer for there, or for the
/// first place of its route there if it finds its way.
pub(crate) fn go_to(world: &mut World, thing: &mut Thing, to: WorldPos) {
    routes::send(world, thing, to);
    if let Some(motion) = thing.motion.as_mut() {
        motion.aim = Aim::Point(motion.waypoint);
        motion.re_aim = true;
    }
}

/// Forgets what a person knew of going round things (`0x4e9b40`), and
/// that it was getting out from among a building's cells.
pub(crate) fn settle(motion: &mut Motion) {
    motion.going_round = false;
    motion.among = false;
    motion.re_aim = true;
    motion.detour = 0;
    motion.blocked = 0;
}

/// Whether a kind of person takes orders from its tribe's player.
pub fn takes_orders(kind: PersonKind) -> bool {
    !matches!(kind, PersonKind::Wild | PersonKind::AngelOfDeath)
}

/// Which buildings a person may walk into as it is: its own flags, and
/// what it works at.
pub(crate) fn pass(world: &World, thing: &Thing) -> Pass {
    let work = thing.person.and_then(|person| person.work);
    Pass {
        entering: thing
            .motion
            .map(|motion| motion.entering)
            .unwrap_or_default(),
        tribe: thing.tribe,
        work,
        work_building: work
            .and_then(|work| world.things.get(work))
            .and_then(|work| work.shape?.building),
        target_building: thing
            .person
            .and_then(|person| person.target)
            .and_then(|target| world.things.get(target))
            .and_then(|target| {
                let (cx, cz) = target.pos.cell();
                world.land.built(cx as i32, cz as i32)
            })
            .map(|built| built.building),
        among: false,
    }
}
