//! The maths edition's own screens: Teacher Mode and its tools, subject packs, Get Ready and the
//! other maths dialogs, Google Drive, in-app updates and Ask AI.
//!
//! Upstream DeckCraft's files reach this code through small hooks (a field, a call, a match arm),
//! listed in `docs/fork-changes.md`; everything else lives here.

pub mod app;
pub mod appearance;
pub mod ask_ai;
pub mod ask_ai_pane;
pub mod calc_basen;
pub mod calc_complex;
pub mod calc_matrix;
pub mod calc_poly;
pub mod calc_sheet;
pub mod calc_stats;
pub mod calculator;
pub mod calculator_apps;
pub mod calculator_forms;
pub mod calculator_ui;
pub mod drive_ui;
pub mod equation_view;
pub mod handwriting;
pub mod handwriting_ui;
mod ink_cloud;
mod ink_layout;
pub mod ink_profile;
pub mod ink_recogniser;
pub(crate) mod logging;
pub mod maths_tools;
pub mod packs;
pub mod published;
pub mod question_source;
pub(crate) mod reroll_overlay;
pub mod shape_snap;
pub mod teacher_overlay;
pub mod update_ui;

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod ask_ai_tests;
#[cfg(test)]
mod cleanup_tests;
#[cfg(test)]
mod clipboard_tests;
#[cfg(test)]
mod drive_tests;
#[cfg(test)]
mod equation_tests;
#[cfg(test)]
mod exam_library_tests;
#[cfg(test)]
mod exam_question_tests;
#[cfg(test)]
mod function_graph_tests;
#[cfg(test)]
mod get_ready_tests;
#[cfg(test)]
mod handwriting_tests;
#[cfg(test)]
mod ink_persist_tests;
#[cfg(test)]
mod ink_tests;
#[cfg(test)]
mod packs_tests;
#[cfg(test)]
mod practice_tests;
#[cfg(test)]
mod question_pane_tests;
#[cfg(test)]
mod question_source_tests;
#[cfg(test)]
mod shape_snap_tests;
#[cfg(test)]
mod teacher_tests;
#[cfg(test)]
mod update_tests;
