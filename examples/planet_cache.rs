//! Generate a trusted local cache once, then load it on subsequent launches.
//! cargo run --example planet_cache -- target/planet-42.bpe
use bevy_planet_engine::World;
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    time::Instant,
};
fn main() -> io::Result<()> {
    let path = std::env::args_os()
        .nth(1)
        .expect("supply an output cache path");
    let world = World::default();
    let start = Instant::now();
    let bake = match File::open(&path) {
        Ok(file) => world.read_planet(190, file)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let planet = world.bake_planet(190);
            println!("generation {:?}", start.elapsed());
            let mut out = BufWriter::new(File::create_new(path)?);
            planet.write_to(&mut out)?;
            out.flush()?;
            planet
        }
        Err(e) => return Err(e),
    };
    let s = bake.sampler();
    println!(
        "total {:?}, {} lakes, {} secondary channels",
        start.elapsed(),
        s.lakes().len(),
        s.branches().len()
    );
    println!("shared CPU water buffers {} bytes", s.hydrology_bytes());
    Ok(())
}
