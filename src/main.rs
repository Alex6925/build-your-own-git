use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;
use sha1::{Digest, Sha1};

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        eprintln!("Usage: mygit <command>");
        std::process::exit(1);
    }

    match args[1].as_str() {
        "init" => init(&args),
        "cat-file" => cat_file(&args),
        "hash-object" => hash_object(&args),
        "ls-tree" => ls_tree(&args),
        "write-tree" => write_tree(&args),   // ← AJOUT ICI
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            std::process::exit(1);
        }
    }
}

fn init(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: mygit init <directory>");
        std::process::exit(1);
    }

    let directory = &args[2];
    let git_dir = Path::new(directory).join(".git");

    if git_dir.exists() {
        eprintln!("Error: .git already exists in {}", directory);
        std::process::exit(1);
    }

    fs::create_dir_all(git_dir.join("objects")).unwrap();
    fs::create_dir_all(git_dir.join("refs/heads")).unwrap();
    fs::create_dir_all(git_dir.join("refs/tags")).unwrap();

    fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();

    println!("Initialized empty Git repository in {}/.git/", directory);
}

fn cat_file(args: &[String]) {
    if args.len() < 4 || args[2] != "-p" {
        eprintln!("Usage: mygit cat-file -p <hash>");
        std::process::exit(1);
    }

    let hash = &args[3];
    let (dir, file) = hash.split_at(2);
    let object_path = Path::new(".git").join("objects").join(dir).join(file);

    let compressed = fs::read(object_path).expect("Object not found");
    let mut decoder = ZlibDecoder::new(&compressed[..]);
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed).unwrap();

    let content = String::from_utf8_lossy(&decompressed);
    if let Some((_header, body)) = content.split_once('\0') {
        print!("{}", body);
    } else {
        print!("{}", content);
    }
}

fn hash_object(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: mygit hash-object [-w] <file>");
        std::process::exit(1);
    }

    let (write_flag, file_arg) = if args[2] == "-w" {
        if args.len() < 4 {
            eprintln!("Usage: mygit hash-object [-w] <file>");
            std::process::exit(1);
        }
        (true, &args[3])
    } else {
        (false, &args[2])
    };

    // Lire le contenu du fichier
    let data = fs::read(file_arg).expect("Cannot read file");

    // Construire la structure "blob <taille>\0<contenu>"
    let header = format!("blob {}\0", data.len());
    let mut store = Vec::new();
    store.extend(header.as_bytes());
    store.extend(&data);

    // Calculer le SHA-1
    let mut hasher = Sha1::new();
    hasher.update(&store);
    let hash = hasher.finalize();
    let hex_hash = format!("{:x}", hash);

    // Si on doit écrire l'objet dans .git/objects/
    if write_flag {
        let (dir, file) = hex_hash.split_at(2);
        let object_dir = Path::new(".git").join("objects").join(dir);
        fs::create_dir_all(&object_dir).unwrap();

        let object_path = object_dir.join(file);
        if !object_path.exists() {
            let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
            encoder.write_all(&store).unwrap();
            let compressed = encoder.finish().unwrap();
            fs::write(object_path, compressed).unwrap();
        }
    }

    println!("{}", hex_hash);
}

fn ls_tree(args: &[String]) {
    if args.len() < 3 {
        eprintln!("Usage: mygit ls-tree <hash>");
        std::process::exit(1);
    }

    let hash = &args[2];
    let (dir, file) = hash.split_at(2);
    let object_path = Path::new(".git").join("objects").join(dir).join(file);

    let compressed = fs::read(object_path).expect("Object not found");
    let mut decoder = ZlibDecoder::new(&compressed[..]);
    let mut decompressed = Vec::new();
    decoder.read_to_end(&mut decompressed).unwrap();

    // Le contenu du tree commence après le \0
    let (_header, body_bytes) = decompressed.split_at(
        decompressed.iter().position(|&b| b == 0).unwrap() + 1
    );

    let mut i = 0;
    while i < body_bytes.len() {
        // Lire les permissions (mode) jusqu'à l'espace
        let space_index = body_bytes[i..].iter().position(|&b| b == b' ').unwrap();
        let mode = String::from_utf8_lossy(&body_bytes[i..i+space_index]);
        i += space_index + 1;

        // Lire le nom du fichier jusqu'au caractère nul
        let null_index = body_bytes[i..].iter().position(|&b| b == 0).unwrap();
        let name = String::from_utf8_lossy(&body_bytes[i..i+null_index]);
        i += null_index + 1;

        // Lire les 20 octets suivants → le SHA-1 brut
        let sha_bytes = &body_bytes[i..i+20];
        i += 20;

        // Convertir le SHA en hexadécimal
        let sha_hex: String = sha_bytes.iter().map(|b| format!("{:02x}", b)).collect();

        println!("{} blob {}    {}", mode, sha_hex, name);
    }
}


// ---------------------
// Stage 5: write-tree
// ---------------------

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len(), 40);
    (0..40)
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i+2], 16).unwrap())
        .collect()
}

fn write_tree_for_dir(path: &Path) -> String {
    let mut entries: Vec<(String, String, Vec<u8>)> = Vec::new();

    for entry in fs::read_dir(path).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();

        if name == ".git" {
            continue;
        }

        let full = entry.path();
        let ft = entry.file_type().unwrap();

        if ft.is_dir() {
            let sha = write_tree_for_dir(&full);
            let bytes = hex_to_bytes(&sha);
            entries.push((name, "40000".to_string(), bytes));
        } else if ft.is_file() {
            // HASH BLOB (réutilise hash-object internement)
            let data = fs::read(&full).unwrap();
            let header = format!("blob {}\0", data.len());

            let mut store = Vec::new();
            store.extend(header.as_bytes());
            store.extend(&data);

            let mut hasher = Sha1::new();
            hasher.update(&store);
            let sha = hasher.finalize();
            let hex = format!("{:x}", sha);

            let (d, f) = hex.split_at(2);
            let objdir = Path::new(".git").join("objects").join(d);
            fs::create_dir_all(&objdir).unwrap();
            let objpath = objdir.join(f);

            if !objpath.exists() {
                let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
                encoder.write_all(&store).unwrap();
                let compressed = encoder.finish().unwrap();
                fs::write(objpath, compressed).unwrap();
            }

            let bytes = hex_to_bytes(&hex);
            entries.push((name, "100644".to_string(), bytes));
        }
    }

    entries.sort_by(|a, b| a.0.cmp(&b.0));

    let mut body = Vec::new();
    for (name, mode, sha_bytes) in entries {
        body.extend(mode.as_bytes());
        body.push(b' ');
        body.extend(name.as_bytes());
        body.push(0);
        body.extend(sha_bytes);
    }

    let header = format!("tree {}\0", body.len());
    let mut final_obj = Vec::new();
    final_obj.extend(header.as_bytes());
    final_obj.extend(&body);

    let mut hasher = Sha1::new();
    hasher.update(&final_obj);
    let sha = hasher.finalize();
    let hex = format!("{:x}", sha);

    let (d, f) = hex.split_at(2);
    let objdir = Path::new(".git").join("objects").join(d);
    fs::create_dir_all(&objdir).unwrap();
    let objpath = objdir.join(f);

    if !objpath.exists() {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&final_obj).unwrap();
        let compressed = encoder.finish().unwrap();
        fs::write(objpath, compressed).unwrap();
    }

    hex
}

fn write_tree(args: &[String]) {
    if args.len() != 2 {
        eprintln!("Usage: mygit write-tree");
        std::process::exit(1);
    }

    let sha = write_tree_for_dir(Path::new("."));
    println!("{}", sha);
}