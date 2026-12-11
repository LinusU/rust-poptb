//! Command line handling. Deliberately dependency-free.

use pop_world::BuildingKind;
use std::path::PathBuf;

pub const USAGE: &str = "\
Usage: poptb [GAME] [options]

GAME is your own copy of Populous: The Beginning, either the GOG offline
installer (setup_populous_the_beginning_*.exe, needs `innoextract`) or an
installed game directory. It defaults to ./gamedata, where an installer is
unpacked the first time.

Options:
  --level N            level to open (default: the first)
  --size WxH           window size (default 1600x900)
  --focus X,Z          look at this cell instead of the level's start
  --yaw DEG --pitch DEG --distance CELLS
                       initial camera
  --commands FILE      orders to give as the game runs: one of the original's
                       command packets per line, as JSON with the fields
                       turn, player, type, a and b
  --turns N            play this many turns before showing anything
  --screenshot FILE    save a screenshot after --frames frames, then quit
  --frames N           frames to render before the screenshot (default 90)
  --click FRAME:X,Y    click the left button at a pixel on a frame, as if
                       with the mouse; may be given more than once
  --drag FRAME:X,Y:X,Y drag a box with the left button on a frame, from one
                       pixel to another; may be given more than once
  --markers            mark triggers and discoveries, as F3 does
  --host PORT          host a game of several players on a port, and wait
                       for the others to join; the host plays the first
                       tribe
  --players N          how many play in a hosted game (default 2)
  --teams A,B,..       the team of each tribe of a hosted game in turn, 1
                       for none (the default); those of a team are allied
  --spell NAME         a spell for every tribe of a hosted game besides the
                       level's: armageddon, bloodlust or teleport
  --lives N            how often each shaman may die in a hosted game
  --opening            begin a hosted game with the opening phase
  --spells A,B,..      the spells every tribe of a hosted game has, in place
                       of the level's (as shown, e.g. blast,land-bridge)
  --buildings A,B,..   the buildings likewise (e.g. hut,guard-tower)
                       before she comes back no more (no limit by default)
  --join HOST:PORT     join a game hosted there, playing the tribe and the
                       level the host gives

Controls: WASD/arrows move, Q/E or right-drag rotate, wheel zooms,
R/F tilt, PageUp/PageDown switch level, F3 marks triggers (a flag)
and discoveries (an \"i\") as an editor would, F5 saves to
saves/quicksave.jsonl and F9 loads it again (which --commands takes
too). Once a level is won or the blue tribe is beaten, what was done in
it is shown, and the space bar opens the next level or begins it again. Click one of the blue tribe's
people to pick it (shift-click to pick more), or drag a box round them,
click the ground to send
them there (shift-click to send them on there after), right-click to let them go. B, or a button in the panel at
the top left, picks a building to lay out (B again for the next), T turns it, Escape puts it away; a click
where it shows green lays it out for the people picked to build. A
click on the map in the corner looks there. A click on a spell in the
panel below it, then on the land, has the shaman cast it there. Where a
level's script flies the camera about, Space or Escape ends it.";

/// A click or drag to make: the frame, the pixel where the button goes
/// down and the one where it comes up.
pub type Click = (u32, (f32, f32), (f32, f32));

#[derive(Debug, Clone)]
pub struct Args {
    pub game: PathBuf,
    pub level: Option<u16>,
    pub width: u32,
    pub height: u32,
    pub focus: Option<(f32, f32)>,
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub distance: Option<f32>,
    pub commands: Option<PathBuf>,
    pub turns: u32,
    pub screenshot: Option<PathBuf>,
    pub frames: u32,
    pub clicks: Vec<Click>,
    pub markers: bool,
    pub host: Option<u16>,
    pub players: usize,
    pub join: Option<String>,
    pub setup: pop_sim::players::Setup,
}

impl Args {
    pub fn parse() -> Result<Self, String> {
        let mut args = Args {
            game: pop_assets::install::default_cache_dir(),
            level: None,
            width: 1600,
            height: 900,
            focus: None,
            yaw: None,
            pitch: None,
            distance: None,
            commands: None,
            turns: 0,
            screenshot: None,
            frames: 90,
            clicks: Vec::new(),
            markers: false,
            host: None,
            players: 2,
            join: None,
            setup: Default::default(),
        };
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
            match arg.as_str() {
                "-h" | "--help" => return Err(String::new()),
                "--level" => args.level = Some(num(&value("--level")?)?),
                "--size" => {
                    let v = value("--size")?;
                    let (w, h) = v.split_once('x').ok_or("--size wants WxH")?;
                    args.width = num(w)?;
                    args.height = num(h)?;
                }
                "--focus" => {
                    let v = value("--focus")?;
                    let (x, z) = v.split_once(',').ok_or("--focus wants X,Z")?;
                    args.focus = Some((num(x)?, num(z)?));
                }
                "--yaw" => args.yaw = Some(num(&value("--yaw")?)?),
                "--pitch" => args.pitch = Some(num(&value("--pitch")?)?),
                "--distance" => args.distance = Some(num(&value("--distance")?)?),
                "--commands" => args.commands = Some(value("--commands")?.into()),
                "--turns" => args.turns = num(&value("--turns")?)?,
                "--screenshot" => args.screenshot = Some(value("--screenshot")?.into()),
                "--frames" => args.frames = num(&value("--frames")?)?,
                "--click" => {
                    let v = value("--click")?;
                    let (frame, at) = v.split_once(':').ok_or("--click wants FRAME:X,Y")?;
                    let (x, y) = at.split_once(',').ok_or("--click wants FRAME:X,Y")?;
                    let at = (num(x)?, num(y)?);
                    args.clicks.push((num(frame)?, at, at));
                }
                "--drag" => {
                    let v = value("--drag")?;
                    let wants = "--drag wants FRAME:X,Y:X,Y";
                    let mut parts = v.split(':');
                    let frame = num(parts.next().ok_or(wants)?)?;
                    let mut pixel = || -> Result<(f32, f32), String> {
                        let (x, y) = parts.next().ok_or(wants)?.split_once(',').ok_or(wants)?;
                        Ok((num(x)?, num(y)?))
                    };
                    let (from, to) = (pixel()?, pixel()?);
                    args.clicks.push((frame, from, to));
                }
                "--markers" => args.markers = true,
                "--host" => args.host = Some(num(&value("--host")?)?),
                "--players" => args.players = num(&value("--players")?)?,
                "--join" => args.join = Some(value("--join")?),
                "--teams" => {
                    let v = value("--teams")?;
                    for (tribe, team) in v.split(',').enumerate() {
                        *args
                            .setup
                            .teams
                            .get_mut(tribe)
                            .ok_or("--teams names at most four")? = num(team)?;
                    }
                }
                "--lives" => args.setup.lives = num(&value("--lives")?)?,
                "--opening" => args.setup.opening = true,
                "--spells" => {
                    let names = value("--spells")?;
                    args.setup.spells = Some(chosen(&names, "spell", |model| {
                        crate::spells::name(model)
                    })?);
                }
                "--buildings" => {
                    let names = value("--buildings")?;
                    args.setup.buildings = Some(chosen(&names, "building", |number| {
                        BuildingKind::from_number(number)
                            .filter(|kind| {
                                !matches!(kind, BuildingKind::MediumHut | BuildingKind::LargeHut)
                            })
                            .map(crate::panel::name)
                    })?);
                }
                "--spell" => {
                    let v = value("--spell")?;
                    let (_, model) = pop_sim::players::EXTRA_SPELLS
                        .into_iter()
                        .find(|&(name, _)| name == v)
                        .ok_or(format!("no spell {v} may be added"))?;
                    args.setup.spell = Some(model);
                }
                other if other.starts_with('-') => return Err(format!("unknown option {other}")),
                other => args.game = other.into(),
            }
        }
        Ok(args)
    }
}

/// The bits of what a list of names chooses, of what is named by number:
/// each as it is shown, in small letters with `-` for a space.
fn chosen(
    names: &str,
    sort: &str,
    name: impl Fn(u8) -> Option<&'static str>,
) -> Result<u32, String> {
    names.split(',').try_fold(0, |bits, wanted| {
        let number = (1..32)
            .find(|&number| {
                name(number).is_some_and(|name| name.to_lowercase().replace(' ', "-") == wanted)
            })
            .ok_or(format!("there is no {sort} {wanted}"))?;
        Ok(bits | 1 << number)
    })
}

fn num<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("not a valid number: {s}"))
}
