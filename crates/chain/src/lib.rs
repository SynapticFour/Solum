// SPDX-License-Identifier: BUSL-1.1
//! Durable JSONL files for Solum.
//!
//! [`lines`] appends whole lines that survive a full disk or a crash.
//! [`ChainFile`] builds a hash-chained log on top of them and keeps the head of
//! the chain in a second file, so that a log that was cut short or replaced is
//! noticed. The audit log and the consent history both use it.
//!
//! A hash chain is **not a signature**. Someone who can write the log *and* the
//! head file can build a consistent pair. Put the head file where the writers of
//! the log cannot reach it, or compare [`ChainFile::head`] with a copy kept
//! elsewhere.

#![forbid(unsafe_code)]

mod chain;
pub mod lines;

pub use chain::{verify_records, ChainError, ChainFile, Head, Record, GENESIS_HASH};
