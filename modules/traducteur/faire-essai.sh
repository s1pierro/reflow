#!/bin/sh
# Refait essai.exe, dans Termux : `pkg install clang lld llvm`, puis `sh faire-essai.sh`.
# clang prévient de trois divisions par zéro : elles sont voulues.
set -e
cd "$(dirname "$0")"
t=$(mktemp -d)
clang -target mipsel-none-elf -march=mips1 -mabi=32 -mno-abicalls -fno-pic -G0 -msoft-float -mno-check-zero-division -O2 -ffreestanding -fno-builtin -Wall -Wno-implicit-fallthrough -Wno-inline-asm -c essai.c -o "$t/e.o"
ld.lld -m elf32ltsmip -z max-page-size=16 -Ttext=0x80010000 -e __start -o "$t/e.elf" "$t/e.o"
llvm-readelf -S -s "$t/e.elf" > "$t/e.txt"
# Tout ce qui va en mémoire, d'un bloc, à partir de 80010000
llvm-objcopy -O binary --only-section=.text --only-section='.rodata*' --only-section='.data*' --set-section-flags .bss=alloc,load,contents --only-section=.bss "$t/e.elf" "$t/e.bin"
# Un nombre de 32 bits, petit bout devant
n() { printf "$(printf '\\%03o\\%03o\\%03o\\%03o' $(($1 & 255)) $(($1 >> 8 & 255)) $(($1 >> 16 & 255)) $(($1 >> 24 & 255)))"; }
taille=$((($(wc -c < "$t/e.bin") + 2047) / 2048 * 2048))
entree=0x$(awk '$8=="__start"{print $2}' "$t/e.txt")
# L'en-tête d'un exécutable de PlayStation : 2 Ko, puis un nombre entier de secteurs
{ printf 'PS-X EXE'; n 0; n 0; n "$entree"; n 0; n 0x80010000; n $taille; n 0; n 0; n 0; n 0; n 0x801ffff0; n 0; } > "$t/e.exe"
dd if=/dev/zero of="$t/e.exe" bs=1 seek=2047 count=1 conv=notrunc 2>/dev/null
cat "$t/e.bin" >> "$t/e.exe"
dd if=/dev/zero of="$t/e.exe" bs=1 seek=$((2047 + taille)) count=1 conv=notrunc 2>/dev/null
cp "$t/e.exe" essai.exe
[ -z "$1" ] || { llvm-objdump -d "$t/e.elf"; grep -E '^ +\[' "$t/e.txt"; } > "$1"
rm -r "$t"
ls -l essai.exe
