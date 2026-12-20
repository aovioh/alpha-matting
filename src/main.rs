mod advisor;
mod budget;
mod ops;
use anyhow::{bail, ensure, Context, Result};
use image::{ImageDecoder, Rgba, RgbaImage};
use serde_json::Value as V;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, path::Path};
mod fur;
mod grid;
mod sam;
use grid::*;
type P = [u8; 4];
type C = [f32; 3];
use serde_json::json;
use std::path::PathBuf;
mod batch;
mod diagnostics;
mod engine;
mod pipeline;
mod plan;
mod workflow;
use diagnostics::*;
use engine::*;
use plan::*;
use workflow::*;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let response = workflow::command(&args)?;
    println!("{}", response);
    Ok(())
}
