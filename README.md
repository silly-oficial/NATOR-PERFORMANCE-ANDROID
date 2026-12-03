# NATOR PERFORMANCE

Aplicativo Android ARM64 (Android 8 ou superior). A interface, o contador e os comandos são escritos em Rust. A integração com o SDK do Shizuku usa uma ponte Android em Java/AIDL.

## Instalação e conexão

Baixe o **NATOR-PERFORMANCE-debug.apk** na execução do workflow **Android APK**, na aba **Actions**.

### Shizuku no celular

1. Instale o [Shizuku v13 ou superior](https://shizuku.rikka.app/) e inicie o serviço. No Android 11 ou superior, o Shizuku pode iniciar com depuração sem fio pelo próprio aparelho.
2. Abra o NATOR, toque em **Conectar via Shizuku** e conceda a permissão solicitada.
3. O NATOR libera as quatro abas após verificar a conexão. Se o serviço do Shizuku parar, o NATOR volta à tela de conexão.

### ADB pelo computador

1. Instale [Android Platform Tools](https://developer.android.com/tools/releases/platform-tools) e [Rust](https://rustup.rs/). Ative a depuração USB, autorize o computador e obtenha o serial com `adb devices`.
2. Execute `cargo run --locked --bin nator-adb -- serve SERIAL` no repositório.
3. Na tela de conexão do NATOR, toque em **Usar ADB pelo computador**, cole o código da sessão e selecione **Verificar e conectar**. Mantenha o código privado.
4. Mantenha a ponte aberta. Para encerrar, termine a ponte e execute `cargo run --locked --bin nator-adb -- disconnect SERIAL`.

O NATOR tenta recuperar a última conexão aprovada ao abrir. Para o Shizuku, o serviço precisa estar ativo. Para o ADB pelo computador, a mesma ponte precisa estar conectada. **Mais → Sistema → Desconectar** apaga a conexão lembrada.

O APK de debug usa uma chave de desenvolvimento. Para atualizar uma instalação anterior com o mesmo identificador, os APKs precisam usar a mesma chave. Desinstalar uma versão anterior pode apagar seus dados locais.

## Usar com um jogo

- **Início** seleciona Minecraft ou outro app instalado e abre o jogo.
- **Turbo** solicita perfis do Android, redução de resolução interna, limite de FPS e taxa de atualização. Um limite de 45 ou 60 FPS, quando suportado, pode ser mais sustentável que um alvo mais alto. Compare no mesmo cenário do jogo e use **Restaurar jogo** para remover as intervenções.
- **Monitor** exibe diagnóstico, temperatura da bateria e um contador experimental no canto superior direito. Conceda permissão de sobreposição quando o Android solicitar, volte ao app e ligue o contador novamente. O contador tenta ler quadros apresentados pela camada `SurfaceView` e os contadores de apresentação do SurfaceFlinger, quando disponíveis. A medição alternativa do HWUI é identificada como **FPS da interface**. Se o Android não fornecer quadros recentes, o contador mostra indisponibilidade. Desligue o contador na mesma aba.
- **Mais** oferece compilação ART de abertura, limpeza manual de processos em cache e animações do sistema em 0,5×. O backup de taxa de tela e animações é separado por método de conexão. Use o mesmo método para restaurar. Na ponte do computador, use também a mesma pasta e serial.


### Resolução e memória

- **Turbo** permite reduzir a resolução interna do jogo até 50%, conforme o suporte do Game Mode. A predefinição de fluidez prepara 60% e um alvo de 60 FPS para aplicar manualmente. A resolução de toda a tela oferece 85%, 75% ou 60% da resolução física e ajusta automaticamente a densidade para manter o tamanho visual. O controle de DPI permite ajustes manuais. A resolução e a densidade anteriores podem ser restauradas pelo mesmo método de conexão.
- **Mais → Memória durante o jogo** verifica a RAM a cada 90 segundos enquanto o NATOR estiver em execução. A limpeza automática só pede ao Android para liberar processos em cache quando há menos de 8% de RAM disponível e o jogo selecionado está em primeiro plano. Trocar de jogo ou desconectar encerra o monitoramento. O Android pode encerrar o NATOR em segundo plano.
- **Turbo → Desempenho bruto** verifica se o Game Mode confirmou escala interna de 50% e a desativação do limitador extra. Após a confirmação, reinicia o jogo e solicita a limpeza de processos em cache. O limite interno do jogo ainda vale. Em aparelhos que recusam o perfil, a resolução de toda a tela é um ajuste separado.
- **Mais → Limpeza máxima** solicita a liberação de processos em cache a cada 30 segundos sem limite mínimo de RAM, enquanto o jogo selecionado está em primeiro plano. A RAM antes e depois é medida quando disponível.
- **Mais → Apps em segundo plano** permite encerrar um app elegível ou suspendê-lo e encerrá-lo com confirmação. Reative pelo mesmo método de conexão. A suspensão impede abrir o app e pode interromper notificações. O Android pode rejeitar a operação.
- Se usar a ponte do computador, atualize o repositório e reinicie `nator-adb` para que reconheça os comandos novos.
- Referências para os ajustes de suspensão e RAM. [Hail](https://github.com/aistra0528/Hail) · [Gerenciamento de memória do Android](https://developer.android.com/topic/performance/memory-management)


### Driver gráfico e taxa de atualização

- **Turbo → Driver gráfico do jogo** oferece ANGLE ou OpenGL ES nativo para o jogo selecionado. O app verifica se há ANGLE de sistema e suporte a Vulkan, mantém as escolhas dos demais apps e permite restaurar a seleção anterior. O botão de teste reabre o jogo. **Verificar driver** confirma Vulkan quando o jogo publica um registro do renderizador ANGLE. ANGLE traduz OpenGL ES para Vulkan, e o resultado de desempenho depende do aparelho e do jogo.
- **Turbo → Fixar maior taxa suportada** detecta a taxa máxima para a resolução ativa e solicita esse valor como mínimo e máximo ao Android. **Restaurar faixa de Hz salva** recupera ambos os valores. As políticas de energia e temperatura ainda podem ajustar a taxa efetiva.
- Referências. [Seleção de driver ANGLE no Android](https://github.com/google/angle/blob/main/doc/DevSetupAndroid.md#angle-driver-choices) · [Política de taxa da tela no AOSP](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/services/core/java/com/android/server/display/mode/DisplayModeDirector.java)


**Mais → Sistema → Ajustes rápidos** permite desligar o desfoque de janelas e pausar avisos flutuantes com um toque. Cada ajuste salva o valor anterior para restauração. Algumas versões do Android podem ignorar um ajuste de aparência.


### Verificar os ajustes

- Em **Turbo → Jogo**, **Aplicar e reabrir em tela cheia** confere se o Android aceitou a nitidez e o limite escolhidos antes de reiniciar. Em fabricantes que ignoram o ajuste por jogo, use **Turbo → Tela**. O NATOR pede tela cheia na tela principal do aparelho ao abrir ou reiniciar.
- Em **Turbo → Tela → Ajustar tamanho manualmente**, os botões +/− alteram apenas o valor escolhido. **Aplicar tamanho manual** grava o DPI exato após sua confirmação.
- Em **Mais → Memória**, a limpeza informa a RAM disponível antes e depois, quando o Android fornece a leitura. Em **Mais → Apps**, o encerramento em lote verifica os apps elegíveis que estavam rodando e conta quantos deixaram de rodar. Apps do sistema, o jogo selecionado e os apps visíveis ou protegidos ficam fora do lote.

Perfis e intervenções dependem da versão do Android, da ROM e de como o jogo implementa o Game Mode. Alterações via ADB não eliminam pausas causadas por geração de chunks, shaders, I/O, rede ou temperatura. O overlay deixa de funcionar se o Android encerrar o processo.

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
bash .github/scripts/package-shizuku.sh dist/NATOR-PERFORMANCE-debug.apk
```

O APK completo é criado em `dist/`. O workflow verifica a assinatura e publica o arquivo diretamente.
