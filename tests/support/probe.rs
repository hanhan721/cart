use std::env;
use std::io::{self, Read};

fn main() {
    println!("cwd={}", env::current_dir().unwrap().display());
    for name in ["JAVA_HOME", "JDK_HOME", "PATH"] {
        println!("{name}={}", env::var(name).unwrap());
    }
    let path = env::var_os("PATH").unwrap();
    println!(
        "first_path={}",
        env::split_paths(&path).next().unwrap().display()
    );
    for arg in env::args().skip(1) {
        println!("arg={arg}");
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    println!("stdin={input}");
    eprintln!("probe stderr");
    std::process::exit(513);
}
