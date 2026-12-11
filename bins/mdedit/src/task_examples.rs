//! The examples a task shows in its SAVED PROMPTS area while it has no saved prompt of its own
//! (`docs/ai-tasks-next-plan.md` 4.6, 1). They are the owner's to change: this is the one place
//! their words are. A click puts one in the instruction box, as a click on a saved prompt does,
//! runs nothing and saves nothing: not to `ai-prompts.md`, not to the history. Run, its text goes
//! into the history as any instruction does.

use super::TaskKind;

/// What the tag at the right of an example says.
pub const TAG: &str = "an example";

/// The most examples a task shows.
pub const MAX: usize = 5;

/// The examples of `task`, in the order they are shown. Each is one line, as the owner would
/// type it.
pub fn of(task: TaskKind) -> &'static [&'static str] {
    match task {
        TaskKind::Notes => &[
            "One note per room, with what to buy",
            "One note per recipe, with the ingredients as a list",
            "One note per meeting, with the decisions at the top",
            "One note per picture: a short title, then what it shows",
            "A single note that gathers everything, with a heading for each file",
        ],
        TaskKind::File => &[
            "By dish and by occasion",
            "By year, then by month",
            "By project, one group per client",
            "Receipts and invoices together, the rest by topic",
            "By the person each note is about",
        ],
        TaskKind::Split => &[
            "One note per chapter",
            "Cut at every heading of the second level",
            "One note per date",
            "Cut where the topic changes",
            "Each numbered step is a note of its own",
        ],
        TaskKind::Rewrite => &[
            "Make the prices a table",
            "Fix the spelling and change nothing else",
            "Turn the bullets into short sentences",
            "Translate into Turkish and keep the headings",
            "Write every date as 2026-12-11",
        ],
        TaskKind::Parts => &[
            "Bullets that match no existing file go into a new file named for their topic, one per topic.",
            "Each bullet goes to the note it is about; what fits nowhere stays here",
            "Move the recipes to the notes of the dishes they belong to",
            "File each line under the heading that fits, and keep their order",
            "Move only the lines about travel",
        ],
    }
}
