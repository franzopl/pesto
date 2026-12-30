//! `.nzb` generation, parsing and the shared metadata model.
//!
//! Module map: `file` writes `.nzb` files to disk, `model` holds the metadata types and TMDb/TVDB/IMDb/MAL
//! reference parsers, `reader` parses `.nzb` XML, and `writer` generates and
//! serializes it.

mod file;
mod model;
mod reader;
mod writer;

use model::*;
#[cfg(test)]
use reader::*;

#[cfg(test)]
mod tests;

pub(crate) use file::create_unique;
pub use file::{write_file, write_unique};
pub use model::{
    format_tmdb_ref, parse_imdb_ref, parse_mal_ref, parse_tmdb_ref, parse_tvdb_ref, NzbMeta,
    ParsedNzb, TmdbKind, TvdbKind,
};
pub use reader::parse;
pub use writer::{generate, wire_subject, wire_subjects};
