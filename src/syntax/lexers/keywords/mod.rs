//! Keyword lists of the languages the generic lexer colours, by family (data only).

mod c_family;
mod managed;
mod scripting;
mod sql;
mod systems;
mod web;

pub(super) use c_family::*;
pub(super) use managed::*;
pub(super) use scripting::*;
pub(super) use sql::*;
pub(super) use systems::*;
pub(super) use web::*;
