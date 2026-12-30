//! Turns extracted characters into structure. Works on plain data only.

pub mod choose;
pub mod correct;
pub mod depends;
mod fonts;
mod glyphs;
pub mod graph;
pub mod highlights;
mod index;
pub mod layers;
mod lines;
pub mod links;
pub mod online;
pub mod outline;
mod passage;
mod shapes;
mod target;
mod text;
pub mod usages;

pub use index::proofs::where_it_ends;
pub use index::{Builder, RULES, SHOWN};
pub use lines::{Line, Run, lines};
pub use passage::{
    Kind, Layout, Needs, Pages, Part, Passage, after, column_of, in_column, line_near,
    lines as lines_of, passage, passage_until,
};
pub use target::line_at;
pub use text::{Query, TextLayer};
