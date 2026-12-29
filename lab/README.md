# Acer diagnostic protocol

## Controls and workloads

C is the Chromium engine selected by `chromium-browser.desktop`. The local Chromium wrapper configures Intel DRI, iHD VA, Wayland and sRGB. The desktop starter also enables dark mode and may write to the existing Chromium profile. Invoke the local wrapper directly with a disposable `--user-data-dir` and the dark mode flag.

U is the release binary built with Cargo.lock at `69e4733b9948c8ccf4b44dbbdaa8b68f9b081714`. Place the executable outside any `/target/` path and clear `SEARCH_PROBE` and `SEARCH_MEASURE` for the production control. Either a `/target/` path or `SEARCH_PROBE` activates the port's test world. The private session bus isolates the production GTK application ID. Use the same isolation for X.

`series-b.csv` is the original 20-site manifest in its original order. SHA-256 `cd829c9fd5fb2afcdddc94bd267a398f059899c5cafeda58aa29e8a941596629`. Use its first 1, 5, 10 or 20 sites in separate launches. Set the first site visible at each checkpoint. Record loaded document identity, expected content, failures or challenges, recycles and reloads without activating background tabs. If that evidence requires foregrounding tabs, use a separate run. Keep any approved replacement manifest with its own hash and explicitly mark the original author replication unrun. See the package's `validation.md` for required sites and repetitions.

`fixtures/wake.html` is the local controlled wake fixture. SHA-256 `d2593eb7b78bbc2bb9492884570bb0e4273a1e8282bd8f14635dfa912e399e21`. Serve this directory over a dedicated loopback HTTP endpoint outside the browser scope. Use the same fixture URL with distinct query values when testing 19 eligible background tabs. The middle marker and second history entry exercise scrolling and Back/Forward. The button must change the output to `Response received`. Record the useful-content and interaction times separately. Keep fixture and public-site measurements separate.

Historical evidence remains in `/home/gal/search-browser-benchmark`. `series-a.csv` preserves the 20 public URLs and order confirmed across 12 Chromium and Search run records in `raw.jsonl` and `raw-long.jsonl`. SHA-256 `8bea29aa058c041896876444b4a2bda8fce62d589317967442dac33dba52d413`. The old Search executable was a loader-adjusted v0.1.0 release. Its exact source commit and binary hash are unverified. The old run accepted a YouTube 404 and engine-dependent Reddit responses. It has two valid Search 20-tab samples under its own rules. Keep those results as historical context and collect fresh data for the pin.

## Private launch

Start each trial from the local Wayland session. Use one browser workload at a time, after the build and other trial work stop. Record compositor/output geometry, scale, power, GPU, live memory pressure, regular browser background activity and effective flags. Keep the existing sessions running. Retain the security sandbox.

The commands below run in a Bash launch shell. Supply an isolated destination for the trial and set `LAB_RUN` to a unique lowercase token, `LAB_MODE` to C or U, and `LAB_SEARCH` to the absolute path of the staged release binary for U. Set `LAB_MEMORY_MAX` and `LAB_SWAP_MAX` from current headroom using the same ceilings for each compared run. A changed ceiling defines a fresh paired condition. Launch through the same Wayland socket throughout the paired runs.

```bash
: "${LAB_RUN:?set a unique trial ID}"
: "${LAB_MODE:?set C or U}"
: "${LAB_DIR:?set a new private trial directory}"
: "${LAB_MEMORY_MAX:?set a common cgroup memory ceiling}"
: "${LAB_SWAP_MAX:?set a common cgroup swap ceiling}"
case "$WAYLAND_DISPLAY" in
  /*) LAB_WAYLAND=$WAYLAND_DISPLAY ;;
  *) LAB_WAYLAND=$XDG_RUNTIME_DIR/${WAYLAND_DISPLAY:?requires Wayland} ;;
esac
test -S "$LAB_WAYLAND" || exit 1
umask 077
mkdir -- "$LAB_DIR" || exit 1
mkdir -- "$LAB_DIR"/{home,config,data,state,cache,runtime} || exit 1
case "$LAB_MODE" in
  C) set -- /home/gal/.local/bin/chromium --force-dark-mode \
       --no-first-run --no-default-browser-check \
       "--user-data-dir=$LAB_DIR/chromium" ;;
  U) set -- "${LAB_SEARCH:?set the staged release binary}" ;;
  *) exit 2 ;;
esac
export LAB_MANAGER_BUS=${DBUS_SESSION_BUS_ADDRESS:?requires live user manager}
export LAB_WAYLAND LAB_DIR LAB_RUN LAB_MEMORY_MAX LAB_SWAP_MAX
env -u SEARCH_PROBE -u SEARCH_MEASURE -u GDK_BACKEND -u DISPLAY \
  HOME="$LAB_DIR/home" XDG_CONFIG_HOME="$LAB_DIR/config" \
  XDG_DATA_HOME="$LAB_DIR/data" XDG_STATE_HOME="$LAB_DIR/state" \
  XDG_CACHE_HOME="$LAB_DIR/cache" DRI_PRIME=pci-0000_00_02_0 \
  LIBVA_DRIVER_NAME=iHD GTK_USE_PORTAL=0 \
  dbus-run-session -- bash -c '
    DBUS_SESSION_BUS_ADDRESS="$LAB_MANAGER_BUS" systemd-run --user --scope \
      --unit="search-lab-$LAB_RUN.scope" --property=MemoryAccounting=yes \
      --property=CPUAccounting=yes --property="MemoryMax=$LAB_MEMORY_MAX" \
      --property="MemorySwapMax=$LAB_SWAP_MAX" \
      env -u LAB_MANAGER_BUS DBUS_SESSION_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS" \
      XDG_RUNTIME_DIR="$LAB_DIR/runtime" WAYLAND_DISPLAY="$LAB_WAYLAND" \
      XDG_SESSION_TYPE=wayland GDK_BACKEND=wayland "$@"
  ' bash "$@"
```

The private D-Bus broker starts outside the measured scope. Inspect activation requests on this private bus and establish provenance for activated helpers. An uncounted browser-specific helper invalidates the measurement. An unavailable desktop integration is a recorded condition. Only stop the newly named trial scope if graceful closure fails.

## Snapshot and evidence

Compile the standard-library-only sampler with the pinned Rust toolchain before timing:

```bash
rustc --edition 2024 -O lab/snapshot.rs -o "$LAB_TOOLS/snapshot"
```

Run it from a separate shell outside the scope. Use one JSONL file per run or label every checkpoint when moving the snapshot into the results table.

```bash
scope="search-lab-$LAB_RUN.scope"
group=$(systemctl --user show --property=ControlGroup --value "$scope")
test -n "$group" && "$LAB_TOOLS/snapshot" "/sys/fs/cgroup$group"
```

The sampler walks the whole cgroup subtree, deduplicates by PID and checks PID/starttime membership before and after reading PSS, RSS and SwapPss. It compares direct parent relationships exposed through `/proc/PID/stat`, including children spawned by nonleader threads. Reparented or bus-activated external helpers require separate provenance checks. `complete=true` establishes stable membership, readable memory for every group PID and no visible direct child outside the group. It does not establish that an auxiliary process with no parent link was counted. The snapshot retains incomplete samples and their reasons. A repeatedly unstable cgroup produces a nonzero exit, so retain that diagnostic with the trial.

Sum KiB before conversion to MiB. Keep cgroup resident charges, RSS, swap, PSS and dedicated GPU memory separate. Calculate CPU seconds from the difference in `cpu_usec` over matching windows and calculate percent of one core against elapsed wall time. Record current group and host PSI, limits and memory.events before and after. Mark incomplete process coverage, OOM, memory ceiling events, material host-pressure interference and any mismatched or failed document as invalid. A browser process still present after closure requires investigation within its own scope.

Capture the diagnostic sequence in series, once per C then U. Record idle at 30 s, 1/5/10/20 loaded in separate launches at 60 s from launch and after 15 s of stable contents, then the U sleep/wake diagnostics in separate profiles. Follow the plan's normal and accelerated sleep windows. Keep initial browser settings and flags explicit, and rerun only affected diagnostic cases after a change. Q owns the final rotated rounds and acceptance.
