fn main() {
    std::process::exit(gallery_syncher::cli::run(std::env::args().skip(1).collect()));
}
