#!/bin/bash
# Google ships its Android build tools for x86-64 Linux only. This makes an
# installed SDK and NDK usable on ARM Linux: the NDK's headers and libraries
# with the system's clang and Rust's linker, and aapt2 through QEMU.
#
# Needs: clang, llvm, qemu-user-static with binfmt, and x86-64 glibc libraries
# (Debian's libc6 and libgcc-s1, unpacked) in $X86_LIBS.
# Undo by moving bin.x86 back to bin, and aapt2.x86 back to aapt2.
set -euo pipefail
NDK=${NDK_HOME:?} SDK=${ANDROID_HOME:?} LIBS=${X86_LIBS:-$HOME/Android/x86-64-libs}
TOOLS=$NDK/toolchains/llvm/prebuilt/linux-x86_64
RUST=$(rustc --print sysroot)/lib/rustlib/aarch64-unknown-linux-gnu/bin

[ -d "$TOOLS/bin.x86" ] || mv "$TOOLS/bin" "$TOOLS/bin.x86"
rm -rf "$TOOLS/bin" "$TOOLS/arm-resources"
mkdir -p "$TOOLS/bin" "$TOOLS/arm-resources"

# The compiler's own headers must match the compiler; its runtime libraries
# must be Android's.
ln -s "$(clang -print-resource-dir)/include" "$TOOLS/arm-resources/include"
ln -s "$(echo "$TOOLS"/lib/clang/*/lib)" "$TOOLS/arm-resources/lib"
for cc in clang clang++; do
    cat > "$TOOLS/bin/$cc" <<EOF
#!/bin/sh
exec $(command -v $cc) --no-default-config -Qunused-arguments \\
    --sysroot="$TOOLS/sysroot" -resource-dir="$TOOLS/arm-resources" \\
    --ld-path="$TOOLS/bin/ld.lld" "\$@"
EOF
done
printf '#!/bin/sh\nexec "%s" -flavor gnu "$@"\n' "$RUST/rust-lld" > "$TOOLS/bin/ld.lld"
ln -s ld.lld "$TOOLS/bin/ld"
for tool in ar nm objcopy ranlib readelf strip; do
    ln -s "$(command -v llvm-$tool)" "$TOOLS/bin/llvm-$tool"
done
# These are scripts that name a target and run `clang` beside them.
cp "$TOOLS"/bin.x86/*-linux-android*-clang{,++} "$TOOLS/bin/"
find "$TOOLS/bin" -type f -exec chmod +x {} +

for aapt2 in "$SDK"/build-tools/*/aapt2; do
    [ -e "$aapt2.x86" ] || mv "$aapt2" "$aapt2.x86"
    printf '#!/bin/sh\nexec env QEMU_LD_PREFIX="%s" "%s" "$@"\n' "$LIBS" "$aapt2.x86" > "$aapt2"
    chmod +x "$aapt2"
    "$aapt2" version
done
