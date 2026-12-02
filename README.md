# NATOR PERFORMANCE

Aplicativo Android ARM64 (Android 8 ou superior) e ponte ADB escritos em Rust. O APK usa a NativeActivity do Android, sem código Java ou Kotlin do projeto. A interface tem quatro abas e reutiliza a identidade visual do Nator V11.

## Instalação e conexão

1. Baixe o artefato **NATOR-PERFORMANCE-Android** na aba **Actions**, no workflow **Android APK**. Extraia o APK de debug.
2. Instale [Android Platform Tools](https://developer.android.com/tools/releases/platform-tools) e [Rust](https://rustup.rs/) no computador.
3. Ative a depuração USB, conecte o Android e autorize este computador no aparelho. Execute `adb devices` e copie o serial listado com estado `device`.
4. No diretório do repositório, execute `adb -s SERIAL install -r NATOR-PERFORMANCE-debug.apk`, ajustando o caminho para o APK.
5. Execute `cargo run --locked --bin nator-adb -- serve SERIAL`. Envie o código da sessão para o Android por um canal de sua escolha, copie-o no aparelho e use **Mais → Colar código → Testar conexão**. O código autoriza comandos no seu dispositivo e deve permanecer privado.
6. Mantenha o computador conectado e a ponte aberta. Para encerrar, termine a ponte e execute `cargo run --locked --bin nator-adb -- disconnect SERIAL`.

O APK de debug usa uma chave de desenvolvimento. Para atualizar uma instalação anterior com o mesmo identificador, os APKs precisam usar a mesma chave. Desinstalar uma versão anterior pode apagar seus dados locais.

## Usar com um jogo

- **Início** seleciona Minecraft ou outro app instalado e abre o jogo.
- **Turbo** solicita perfis do Android, redução de resolução interna, limite de FPS e taxa de atualização. Um limite de 45 ou 60 FPS, quando suportado, pode ser mais sustentável que um alvo mais alto. Compare no mesmo cenário do jogo e use **Restaurar jogo** para remover as intervenções.
- **Monitor** exibe diagnóstico, temperatura da bateria e um contador experimental no canto superior direito. Conceda permissão de sobreposição quando o Android solicitar, volte ao app e ligue o contador novamente. O contador usa apresentações da camada `SurfaceView` identificada pelo pacote. Se a ROM não fornecer dados compatíveis, mostra indisponibilidade. Desligue o contador na mesma aba.
- **Mais** oferece compilação ART de abertura, limpeza manual de processos em cache e animações do sistema em 0,5×. Os backups de taxa de tela e animações ficam em `.nator-backup/` no computador. Use a mesma pasta e serial para restaurar.

Perfis e intervenções dependem da versão do Android, da ROM e de como o jogo implementa o Game Mode. Alterações via ADB não eliminam pausas causadas por geração de chunks, shaders, I/O, rede ou temperatura. A reescrita substitui a integração Shizuku por uma ponte ADB e a limpeza automática por uma ação manual. O overlay deixa de funcionar se o Android encerrar o processo.

- [Android Game Mode](https://developer.android.com/games/optimize/adpf/gamemode/about)
- [Intervenções de Game Mode](https://developer.android.com/games/optimize/adpf/gamemode/gamemode-interventions)
- [Redução de FPS](https://developer.android.com/games/optimize/adpf/gamemode/fps-throttling)

## Build

Requisitos locais do APK: JDK, Android SDK 34, Build Tools 35.0.0 e NDK 27.2.12479018. Defina `ANDROID_SDK_ROOT` e `ANDROID_NDK_HOME` conforme a instalação.

```sh
rustup target add aarch64-linux-android
cargo install cargo-apk --version 0.9.1 --locked
cargo test --locked --all-targets
cargo apk build --locked --lib
```

O APK é criado em `target/debug/apk/`. O workflow verifica a assinatura antes de publicar o artefato de cada execução.
