//! Dice & calculator: chance and sums that a model does not make up. A roll is made by the engine, which puts it
//! down for everyone to see (`Turns::rolled`); a sum (`sums.rs`) is worked out where the tool runs. They look at no
//! project, so they are offered by themselves (`project::Reach::dice`).

use super::Plugin;
use serde_json::{Value, json};

pub const ID: &str = "dice";
/// The seats' tools, as `project::tools` names them.
pub const ROLL: &str = "dice_roll";
pub const SUM: &str = "dice_calculate";

pub struct Dice;

impl Plugin for Dice {
    fn id(&self) -> &'static str {
        ID
    }

    fn name(&self) -> &'static str {
        "Dice & calculator"
    }

    fn about(&self) -> &'static str {
        "Seats roll dice that everyone sees, and work out sums instead of guessing."
    }

    fn icon(&self) -> &'static str {
        "lucide/dices"
    }

    fn tags(&self) -> &'static [&'static str] {
        &["conversations"]
    }

    fn since(&self) -> &'static str {
        "0.27.0"
    }

    fn features(&self) -> &'static [&'static str] {
        &[
            "A seat rolls the dice you roll with /roll, such as 2d6+1, if its model takes tools. The app rolls, not the model.",
            "Each roll is a line in the conversation before the seat has said a word of it, so none can be left out or made up. One made for a private answer is yours to see alone.",
            "Characters roll too, for games and stories.",
            "The calculator takes + - * / % ^, brackets, and round, floor, ceil, abs, sqrt, min, max, ln, log, exp, sin, cos and tan.",
        ]
    }

    fn with_projects(&self) -> bool {
        false
    }

    fn tools(&self) -> Vec<(&'static str, &'static str, Value)> {
        vec![
            (
                "roll",
                "Rolls dice. Everyone in the conversation sees the result at once.",
                json!({ "type": "object", "required": ["dice"], "properties": {
                    "dice": { "type": "string", "description": "Such as d20, 2d6 or 3d8+2" },
                    "for": { "type": "string", "description": "What it is for, in a few words" },
                } }),
            ),
            (
                "calculate",
                "Works out a sum, exactly where it can be. An answer that is rounded says about.",
                json!({ "type": "object", "required": ["sum"], "properties": {
                    "sum": { "type": "string", "description": "Such as (12.5 + 3) * 4 / 7, with + - * / % ^ and round, floor, ceil, abs, sqrt, min, max, ln, log, exp, sin, cos, tan" },
                } }),
            ),
        ]
    }
}
