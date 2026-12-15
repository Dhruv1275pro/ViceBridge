ViceBridge (AURA v1.0.3 fork) - Windows NVIDIA / Wine+D3DMetal

SOMENTE PLACAS NVIDIA. Placas AMD (ex.: RX 580) nao funcionam.
NVIDIA CARDS ONLY. AMD cards (e.g. RX 580) do not work.

(LEMBRANDO QUE ESTA BUILD FOI TESTADA E FEITA DIRETAMENTE PARA MEU PC "GTX1660 6GB, 16RAM, WIN10, DRIVER 621.57 E XEON E5 2640 V3)
(E CASO TENHA CONFIGURACOES PRONTA NO SETTINGS.INI FORAM FEITAS TOTALMENTE PARA MINHA CONFIGURACAO)

(NOTE: THIS BUILD WAS TESTED AND MADE FOR MY PC: GTX 1660 6GB, 16 GB RAM, WIN10, DRIVER 621.57, XEON E5-2640 V3)
(ANY READY-MADE SETTINGS IN SETTINGS.INI WERE MADE ENTIRELY FOR MY CONFIGURATION)

No game files are included. / Nenhum arquivo do jogo incluso.

PT-BR
ATUALIZAR DA v1.0.0, v1.0.1 OU v1.0.2 PARA A v1.0.3 (sem baixar tudo de novo)
1. Feche o jogo.
2. Baixe o zip UPDATE da release e extraia por cima da sua pasta ViceBridge (substituir tudo).
   Troca o ViceBridge.exe, o launcher, options.ini, README e o settings.ini (F10).
   Seus saves (data\7952987A\saves) nao sao tocados.
3. Abra o aura.cmd normalmente. Na v1.0.3 os shaders sao preparados de novo UMA vez
   (correcao de objetos pretos/piscando na NVIDIA): espere o contador chegar a 100%.

GERACAO DE QUADROS: no F10, "Gerador de quadros" (xess, mvfg...) e "Geracao de quadros"
(off ou 2x). Desligar no F10 agora desliga na hora.
MEMORIA: RAM + arquivo de paginacao precisam somar 32 GB ou mais (40 recomendado);
o aura.cmd avisa se for menos.

INSTALAR DO ZERO
1. Extraia o zip inteiro numa pasta sua (nao abra os arquivos de dentro do WinRAR).
2. Rode o configure.cmd e digite o caminho da pasta onde esta o game_scarlett_master.exe.
3. Heap de shaders da NVIDIA (evita o crash 0x887A0005): o aura.cmd confere sozinho e, se precisar, pede administrador UMA vez (aceite). Se preferir: botao direito em fix-nvidia-crash-ADMIN.cmd > Executar como administrador.
4. Se voce ja jogava por outro larp: copie a pasta data\7952987A\saves da pasta antiga para ViceBridge\data\7952987A\saves. Nao copie a pasta cache.
5. Abra o aura.cmd. Na primeira abertura o jogo compila as pipelines e os shaders para a sua placa (demora, e acontece uma vez so). Nao feche o jogo enquanto o contador nao chegar a 100%.
7. OPCIONAL: deixei um save na pasta save-pronto para quem nao tiver save ou nao quiser jogar o prologo. Copie a pasta save-pronto\0009000000000001 para ViceBridge\data\7952987A\saves (feche o jogo antes; se ja tiver um save seu, faca backup dele).
Logs: logs\play.log, e cada execucao em logs\old.

EN
UPDATE FROM v1.0.0, v1.0.1 OR v1.0.2 TO v1.0.3 (no full download)
1. Close the game.
2. Download the UPDATE zip from the release and extract it over your ViceBridge folder (replace all).
   It replaces ViceBridge.exe, the launcher, options.ini, README and settings.ini (F10).
   Your saves (data\7952987A\saves) are not touched.
3. Open aura.cmd as usual. v1.0.3 prepares the shaders again ONCE (fix for black or
   flickering objects on NVIDIA): wait for the counter to reach 100%.

FRAME GENERATION: in F10, "Frame generator" (xess, mvfg...) and "Frame generation"
(off or 2x). Turning it off in F10 now turns it off at once.
MEMORY: RAM + page file must add up to 32 GB or more (40 recommended); aura.cmd
warns when it is less.

FRESH INSTALL
1. Extract the whole zip to a folder of yours (do not run files from inside WinRAR).
2. Run configure.cmd and type the path of the folder with game_scarlett_master.exe.
3. NVIDIA shader heap (prevents the 0x887A0005 crash): aura.cmd checks it and, if needed, asks for administrator ONCE (accept). Or: right click fix-nvidia-crash-ADMIN.cmd > Run as administrator.
4. If you already played with another larp: copy data\7952987A\saves from the old folder to ViceBridge\data\7952987A\saves. Do not copy the cache folder.
5. Open aura.cmd. On the first start the game compiles pipelines and shaders for your card (slow, once). Do not close the game before the counter reaches 100%.
7. OPTIONAL: there is a save in the save-pronto folder for anyone with no save or who wants to skip the prologue. Copy save-pronto\0009000000000001 into ViceBridge\data\7952987A\saves (close the game first; back up your own save if you have one).
Logs: logs\play.log, and each run in logs\old.

bin\xess: frame generation files, see bin\xess\LICENSE.txt.

GPL-3.0-or-later. Source: https://github.com/nogueiraaaabb/aura (tag v1.0.3).
