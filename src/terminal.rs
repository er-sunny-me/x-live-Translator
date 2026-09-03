// Terminal UI utilities for clean status display

pub fn print_banner() {
    println!("╔══════════════════════════════════════╗");
    println!("║   Rust Live Voice Translator        ║");
    println!("║   Powered by Gemini 3.1 Flash Live   ║");
    println!("╚══════════════════════════════════════╝");
}

pub fn print_section_header(title: &str) {
    println!();
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("  {}", title);
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
}

pub fn print_status(label: &str, value: &str) {
    println!("  • {}: {}", label, value);
}

pub fn print_warning(message: &str) {
    eprintln!("⚠️  WARNING: {}", message);
}

pub fn print_error(message: &str) {
    eprintln!("❌ ERROR: {}", message);
}

pub fn print_success(message: &str) {
    println!("✓ {}", message);
}

pub fn print_info(message: &str) {
    println!("ℹ️  {}", message);
}
