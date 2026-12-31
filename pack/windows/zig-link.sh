#!/bin/zsh
# Links BeatAI.exe with zig, which brings its own Windows libraries. Called by cargo; see make_windows.sh.
args=()
for a in "$@"; do
  case $a in
    -lgcc|-lgcc_eh|-lgcc_s|-lmsvcrt|-lmingwex|-lmingw32|-l:libpthread.a|-Wl,--disable-auto-image-base|-Wl,--dynamicbase) ;;
    --target=*) ;;
    -lwindows.*) args+=(${HOME}/.cargo/registry/src/*/windows_x86_64_gnullvm-*/lib/lib${a#-l}.a([1]));;
    -Wl,-Bdynamic|-Wl,-Bstatic) ;;
    *) args+=("$a");;
  esac
done
exec zig cc -target x86_64-windows-gnu "${args[@]}" "$BEATAI_MATH"
