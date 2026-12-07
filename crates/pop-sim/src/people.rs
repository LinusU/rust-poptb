//! What a person does in a turn.
//!
//! Every turn a person is first moved by the walking step
//! ([`crate::motion`]) and then does what the state it is in says, which
//! may be to go into another state: [`crate::wild`] for wild men,
//! [`crate::followers`] for a tribe's people. See "People" in
//! `docs/original-engine.md`.

use pop_world::{
    Aim, Entering, Motion, Order, Pass, PersonKind, State, Thing, ThingClass, ThingId, World, WorldPos,
};

use crate::{build, followers, groups, motion, routes, wild, wood};

/// The middle of the cell a place is in.
pub(crate) fn cell_middle(of: WorldPos) -> WorldPos {
    WorldPos::new((of.x & 0xfe00) | 0x100, (of.z & 0xfe00) | 0x100)
}

/// The state a kind of person is in when it has nothing else to be in.
pub fn default_state(kind: PersonKind) -> State {
    match kind {
        PersonKind::Wild => State::ROAMING,
        PersonKind::AngelOfDeath => State(28),
        _ => State::UNDER_ORDERS,
    }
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
    // Jolted, it forgets what it knew of going round things.
    if let Some(motion) = thing.motion.as_mut()
        && motion.jolted()
    {
        settle(motion);
    }
    // A new order has it drop what it was doing.
    if thing.person.is_some_and(|person| person.new_order) {
        if let Some(motion) = thing.motion.as_mut() {
            settle(motion);
        }
        enter(world, &mut thing, default_state(kind));
        if let Some(person) = thing.person.as_mut() {
            person.new_order = false;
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
    if !thing.motion.is_some_and(|motion| motion.held) {
        let pass = pass(world, &thing);
        let way_out = build::way_out(world, &thing, pass);
        let among = thing.motion.is_some_and(|motion| motion.among);
        motion::advance(&mut thing, &world.land, Pass { among, ..pass }, way_out);
        routes::follow(world, &mut thing);
    }
    // Whoever looks through the cells this turn finds it where it is.
    world.things.move_to(id, thing.pos);
    if kind == PersonKind::Shaman {
        followers::draw_a_look(world, &thing);
    }
    let next = match thing.person.map(|person| person.state) {
        Some(State::WAITING | State::STROLLING | State::STARING) => anyones(world, &mut thing),
        _ if kind == PersonKind::Wild => wild::turn(world, &mut thing),
        _ => followers::turn(world, &mut thing),
    };
    if let Some(state) = next {
        enter(world, &mut thing, state);
    }
    followers::look_for_work(&mut thing);
    if let Some(motion) = thing.motion.as_mut() {
        motion.shaken = false;
        motion.thrown = false;
    }
    world.things.put_back(thing);
}

/// Gives a person an order from its player. It drops what it was doing
/// for it there and then, not on its next turn.
pub fn give_order(world: &mut World, id: ThingId, order: Order) {
    let Some(mut thing) = world.things.get(id).cloned() else {
        return;
    };
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    // The order it had is taken away, and with it the group it walked
    // in for it.
    groups::leave(&mut thing, &world.rules, &mut world.random);
    let (Some(person), Some(motion)) = (thing.person.as_mut(), thing.motion.as_mut()) else {
        return;
    };
    person.order = Some(order);
    settle(motion);
    enter(world, &mut thing, default_state(kind));
    if let Some(person) = thing.person.as_mut() {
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
    let home = default_state(kind);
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
        _ => None,
    }
}

/// Puts a person into a state. Whatever it was doing about its facing and
/// stopping is forgotten, it draws a new speed (but for the few states
/// that keep the old), and the state sets up what it needs. The state's
/// first stage is left to set itself up on the person's next turn in it.
pub fn enter(world: &mut World, thing: &mut Thing, state: State) {
    let (land, rules, random) = (&world.land, &world.rules, &mut world.random);
    let ThingClass::Person(kind) = thing.class else {
        return;
    };
    let (Some(mut person), Some(mut motion)) = (thing.person, thing.motion) else {
        return;
    };
    person.came_from = person.state;
    person.state = state;
    // Whatever group it walked in will find that it has gone.
    person.in_group = false;
    motion.facing_held = false;
    motion.slows_to_stop = false;
    motion.turns_at_once = false;
    motion.faces_backwards = false;
    motion.finds_way = false;
    // It may go into no building until something says otherwise.
    motion.entering = Entering::No;
    if !state.keeps_speed() {
        motion.speed = rules.roll_speed(kind, random);
    }
    person.entered = true;
    person.stage = 0;
    person.countdown = 0;
    person.idle = 0;
    if !state.keeps_work() {
        person.work = None;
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
        _ => {}
    }
    thing.person = Some(person);
    thing.motion = Some(motion);
    // The tree takes a blow, which costs it a little of its wood.
    if state == State::AT_TREE
        && let Some(tree) = person.target
    {
        wood::change(world, tree, -1);
    }
    followers::leave_spot(world, thing, state);
    // A state may send it straight on to another.
    if let Some(next) = followers::begin(world, thing, state) {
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

/// Forgets what a person knew of going round things.
pub(crate) fn settle(motion: &mut Motion) {
    motion.going_round = false;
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
        entering: thing.motion.map(|motion| motion.entering).unwrap_or_default(),
        tribe: thing.tribe,
        work,
        work_building: work
            .and_then(|work| world.things.get(work))
            .and_then(|work| work.shape?.building),
        among: false,
    }
}
