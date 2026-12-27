use super::base_declarations;

#[test]
fn standard_runtime_modules_are_declared_without_node_aliases() {
    let declarations = base_declarations();
    for name in [
        "buffer",
        "path",
        "url",
        "crypto",
        "zlib",
        "console",
        "process",
        "os",
        "fs/promises",
        "net",
    ] {
        assert!(
            declarations.contains(&format!("declare module \"{name}\"")),
            "missing Standard Runtime module {name}"
        );
    }
    // The alias, not the four letters: `node` is also an ordinary field
    // name — a dock group carries the id of the layout node it mirrors.
    assert!(!declarations.contains("declare module \"node:"));
    assert!(!declarations.contains("from \"node:"));
    assert!(!declarations.contains("export const fs: FileSystem"));
    assert!(!declarations.contains("export const process: Process"));
    assert!(declarations.contains("declare function fetch"));
}

#[test]
fn standard_names_only_claim_standard_compatible_contracts() {
    let declarations = base_declarations();

    assert!(!declarations.contains("declare module \"fs\""));
    assert!(declarations.contains("readFile(path: string): Promise<Uint8Array>;"));
    assert!(declarations.contains(
        "readFile(path: string, encoding: \"utf8\" | { encoding: \"utf8\" }): Promise<string>;"
    ));
    assert!(
        declarations
            .contains("writeFile(path: string, contents: string | Uint8Array): Promise<void>;")
    );
    assert!(declarations.contains("export interface Dirent"));
    assert!(declarations.contains("isDirectory(): boolean;"));
    assert!(declarations.contains("readdir(path: string): Promise<string[]>;"));
    assert!(
        declarations.contains(
            "readdir(path: string, options: { withFileTypes: true }): Promise<Dirent[]>;"
        )
    );

    assert!(declarations.contains("declare module \"websocket\""));
    assert!(declarations.contains("export const WebSocket: WebSocketType;"));
    assert!(!declarations.contains("declare module \"gpui/websocket\""));
    assert!(!declarations.contains("declare const WebSocket:"));
    assert!(declarations.contains("text(): Promise<string>;"));
    assert!(declarations.contains("json(): Promise<unknown>;"));

    for fake_system_member in [
        "export const env:",
        "export function cwd()",
        "export function homedir()",
        "export function tmpdir()",
    ] {
        assert!(
            !declarations.contains(fake_system_member),
            "fake system member remained declared: {fake_system_member}"
        );
    }
    // Outside every `declare module` block, which is what makes it global.
    // `var` rather than `const` so it merges with the ambient `Window`.
    assert!(
        declarations.contains("declare var window:"),
        "`window` must stay a top-level declaration, or it is not a global"
    );
}

#[test]
fn websocket_binary_and_text_messages_are_declared() {
    let declarations = base_declarations();
    assert!(declarations.contains("export interface WebSocketSocket {"));
    assert!(declarations.contains("read(): Promise<string | Uint8Array>;"));
    assert!(declarations.contains("write(data: string | Uint8Array): Promise<void>;"));
    assert!(declarations.contains("close(): Promise<void>;"));
    assert!(declarations.contains("export interface WebSocketConnectOptions {"));
    assert!(declarations.contains("headers?: Readonly<Record<string, string>>;"));
    assert!(declarations.contains(
        "connect(url: string, options?: WebSocketConnectOptions): Promise<WebSocketSocket>;"
    ));
}

#[test]
fn raw_tcp_reads_preserve_bytes_and_expose_eof() {
    let declarations = base_declarations();
    assert!(declarations.contains("read(maxBytes?: number): Promise<Uint8Array | null>;"));
}
