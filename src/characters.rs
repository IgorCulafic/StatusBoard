//! The pixel cast: one little character per AI. Sprites are 13 cells wide and
//! stand with their feet on row 17 of a scene.

use crate::model::Agent;

pub struct Character {
    pub body: &'static [&'static str],
    pub legs: &'static [&'static str],
    /// Main colour at (column, row) of the sprite, for those with a gradient.
    pub colour: fn(usize, usize) -> u32,
    /// Columns and row (in the body) of the eyes, their height and colour.
    pub eyes: ([(i32, i32); 2], i32, u32),
    /// Where a welding mask or glasses go: x, y, width, height in the body.
    pub face: (i32, i32, i32, i32),
    /// Middle of the top of the head, for hats.
    pub crown: (i32, i32),
}

impl Character {
    /// Scene row of the first body row.
    pub fn top(&self) -> i32 {
        18 - (self.legs.len() + self.body.len()) as i32
    }

    /// The colour a sprite letter stands for.
    pub fn pixel(&self, letter: u8, x: usize, y: usize) -> Option<u32> {
        Some(match letter {
            b'#' => (self.colour)(x, y),
            b'k' => INK,
            b'w' => WHITE,
            b'o' => 0xA98BFA, // saddle, side panels
            b'b' => 0x7A5236, // capybara snout
            b'p' => 0x8B5CF6, // capybara scarf
            b'c' => 0x9ED8FF, // water spout
            b'g' => 0x2F81F7, // goggles
            _ => return None,
        })
    }
}

pub const INK: u32 = 0x17110D;
pub const WHITE: u32 = 0xF1F4FA;

fn blend(a: u32, b: u32, t: f32) -> u32 {
    let mix = |shift: u32| {
        let (from, to) = (((a >> shift) & 255) as f32, ((b >> shift) & 255) as f32);
        ((from + (to - from) * t.clamp(0.0, 1.0)) as u32) << shift
    };
    mix(16) | mix(8) | mix(0)
}

/// The blocky Claude Code character.
pub const CLAUDE: Character = Character {
    body: &[
        "..#########..",
        "..#########..",
        "..#########..",
        "..#########..",
        "#############",
        "#############",
        "..#########..",
        "..#########..",
    ],
    legs: &["..#.#...#.#..", "..#.#...#.#.."],
    colour: |_, _| 0xD97757,
    eyes: ([(4, 2), (8, 2)], 2, INK),
    face: (3, 1, 7, 5),
    crown: (6, 0),
};

/// A Claude subagent: the same shape, paler.
const HELPER: Character = Character { colour: |_, _| 0xF0AE92, ..CLAUDE };

const GPT: Character = Character {
    body: &[
        "......w......",
        "...#######...",
        "..#########..",
        "..#kkkkkkk#..",
        "..#kkkkkkk#..",
        "..#########..",
        "...#######...",
        ".....###.....",
        "..#########..",
    ],
    legs: &["...##...##...", "...##...##...", "..###...###.."],
    colour: |_, _| 0x14B88E,
    eyes: ([(4, 3), (8, 3)], 2, WHITE),
    face: (3, 2, 7, 4),
    crown: (6, 1),
};

const GEMINI: Character = Character {
    body: &[
        "......#......",
        "......#......",
        ".....###.....",
        "....#####....",
        "..#########..",
        "#############",
        "..#########..",
        "....#####....",
        ".....###.....",
        "......#......",
    ],
    legs: &["....#...#....", "...##...##..."],
    colour: |x, _| blend(0x3F8CFF, 0xB06CF0, x as f32 / 12.0),
    eyes: ([(5, 4), (7, 4)], 2, INK),
    face: (4, 3, 5, 4),
    crown: (6, 1),
};

const LLAMA: Character = Character {
    body: &[
        "........#.#..",
        "........###..",
        "........####.",
        "........#####",
        "........###..",
        "#.......###..",
        "##oooo####...",
        "##oooo####...",
        ".#########...",
        ".#########...",
    ],
    legs: &[".#.#...#.#...", ".#.#...#.#..."],
    colour: |_, _| 0xE9D7B0,
    eyes: ([(10, 2), (10, 2)], 1, INK),
    face: (8, 1, 4, 3),
    crown: (9, 1),
};

/// DeepSeek's whale, spout and all.
const WHALE: Character = Character {
    body: &[
        "........c.c..",
        ".........c...",
        ".........c...",
        "....######...",
        "#..########..",
        "##.#########.",
        ".############",
        ".############",
        "..#wwwwwwww#.",
        "...wwwwwww...",
    ],
    legs: &["....#...#....", "...##..##...."],
    colour: |_, _| 0x4D6BFE,
    eyes: ([(10, 6), (10, 6)], 1, WHITE),
    face: (8, 5, 5, 3),
    crown: (6, 3),
};

/// Mistral's cat, in its sunset colours.
const CAT: Character = Character {
    body: &[
        ".#.......#...",
        ".##.....##...",
        ".###...###...",
        "###########..",
        "###########..",
        "w#wwwkwww#w..",
        ".#########...",
        "#..#####.....",
        "#..#####.....",
        ".########....",
    ],
    legs: &["..##..##.....", "..##..##....."],
    colour: |_, y| match y {
        0..3 => 0xFFD23F,
        3..6 => 0xFFAA1F,
        6..9 => 0xFF7A18,
        _ => 0xE8452C,
    },
    eyes: ([(3, 3), (7, 3)], 2, INK),
    face: (1, 2, 9, 4),
    crown: (5, 2),
};

/// Qwen's capybara.
const CAPYBARA: Character = Character {
    body: &[
        "..#..#.......",
        "..######.....",
        ".########....",
        ".#######bbb..",
        ".#######bbb..",
        ".#######bb...",
        "..pppppp.....",
        ".########....",
        "##########...",
        "##########...",
    ],
    legs: &[".##.....##...", ".##.....##..."],
    colour: |_, _| 0xB98A5E,
    eyes: ([(3, 2), (6, 2)], 1, INK),
    face: (2, 1, 7, 4),
    crown: (4, 1),
};

/// An original astronaut for Grok.
const ASTRONAUT: Character = Character {
    body: &[
        "....#####....",
        "...#######...",
        "..##kkkkk##..",
        "..#kkkkkkk#..",
        "..##kkkkk##..",
        "...#######...",
        "..o#######o..",
        ".oo##www##...",
        ".oo#######...",
        "...#######...",
    ],
    legs: &["...##...##...", "...##...##..."],
    colour: |_, _| 0xC6CEDD,
    eyes: ([(5, 3), (8, 3)], 1, WHITE),
    face: (3, 2, 7, 3),
    crown: (6, 0),
};

/// GitHub Copilot's goggled head.
const COPILOT: Character = Character {
    body: &[
        "...#######...",
        "..#########..",
        ".#ggg###ggg#.",
        ".#gkg###gkg#.",
        ".#ggg###ggg#.",
        "##wwwwwwwww##",
        "##wwwwwwwww##",
        "..wwwwwwwww..",
        "...wwwwwww...",
    ],
    legs: &["...##...##...", "...##...##...", "..###...###.."],
    colour: |_, _| 0x8E99AB,
    eyes: ([(4, 6), (8, 6)], 2, INK),
    face: (2, 2, 9, 6),
    crown: (6, 0),
};

/// Any other program or job.
const ROBOT: Character = Character {
    body: &[
        ".............",
        "......#......",
        "..#########..",
        "..#kkkkkkk#..",
        "..#kkkkkkk#..",
        "..#########..",
        "....#####....",
        "..#########..",
        "..#########..",
    ],
    legs: &["...##...##...", "...##...##...", "..###...###.."],
    colour: |_, _| 0x5EA8FF,
    eyes: ([(4, 3), (8, 3)], 2, 0x8FE3FF),
    face: (3, 2, 7, 4),
    crown: (6, 2),
};

pub fn of(agent: Agent, helper: bool) -> &'static Character {
    match agent {
        Agent::Claude if helper => &HELPER,
        Agent::Claude => &CLAUDE,
        Agent::Gpt => &GPT,
        Agent::Gemini => &GEMINI,
        Agent::Llama => &LLAMA,
        Agent::DeepSeek => &WHALE,
        Agent::Mistral => &CAT,
        Agent::Qwen => &CAPYBARA,
        Agent::Grok => &ASTRONAUT,
        Agent::Copilot => &COPILOT,
        Agent::Other => &ROBOT,
    }
}
