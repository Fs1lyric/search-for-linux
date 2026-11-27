#!/usr/bin/env python3
# Real clicks and keys for headless checks (no xdotool here): XTEST over ctypes.
# Usage: xin.py click X Y | press X Y | release | glide X0 Y0 X1 Y1 | type TEXT | key KEYSYM[+KEYSYM…]  (XTEST on $DISPLAY)
import ctypes, sys, time
x = ctypes.CDLL("libX11.so.6"); t = ctypes.CDLL("libXtst.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
d = ctypes.c_void_p(x.XOpenDisplay(None))
def flush(): x.XFlush(d); time.sleep(0.05)
if sys.argv[1] == "shiftclick":
    sh = x.XKeysymToKeycode(d, x.XStringToKeysym(b"Shift_L"))
    t.XTestFakeKeyEvent(d, sh, 1, 0); flush()
    t.XTestFakeMotionEvent(d, -1, int(sys.argv[2]), int(sys.argv[3]), 0); flush()
    t.XTestFakeButtonEvent(d, 1, 1, 0); flush(); t.XTestFakeButtonEvent(d, 1, 0, 0); flush()
    t.XTestFakeKeyEvent(d, sh, 0, 0); flush()
elif sys.argv[1] == "click":
    t.XTestFakeMotionEvent(d, -1, int(sys.argv[2]), int(sys.argv[3]), 0); flush()
    t.XTestFakeButtonEvent(d, 1, 1, 0); flush(); t.XTestFakeButtonEvent(d, 1, 0, 0); flush()
elif sys.argv[1] == "press":
    t.XTestFakeMotionEvent(d, -1, int(sys.argv[2]), int(sys.argv[3]), 0); flush()
    t.XTestFakeButtonEvent(d, 1, 1, 0); flush()
elif sys.argv[1] == "release":
    t.XTestFakeButtonEvent(d, 1, 0, 0); flush()
elif sys.argv[1] == "glide":
    # glide X0 Y0 X1 Y1: the pointer carried there in small steps.
    x0, y0, x1, y1 = map(int, sys.argv[2:6])
    for i in range(1, 41):
        t.XTestFakeMotionEvent(d, -1, x0 + (x1 - x0) * i // 40, y0 + (y1 - y0) * i // 40, 0); x.XFlush(d); time.sleep(0.015)
    flush()
elif sys.argv[1] == "move":
    t.XTestFakeMotionEvent(d, -1, int(sys.argv[2]), int(sys.argv[3]), 0); flush()
elif sys.argv[1] == "rightclick":
    t.XTestFakeMotionEvent(d, -1, int(sys.argv[2]), int(sys.argv[3]), 0); flush()
    t.XTestFakeButtonEvent(d, 3, 1, 0); flush(); t.XTestFakeButtonEvent(d, 3, 0, 0); flush()
elif sys.argv[1] in ("down", "up"):
    k = x.XKeysymToKeycode(d, x.XStringToKeysym(sys.argv[2].encode()))
    t.XTestFakeKeyEvent(d, k, 1 if sys.argv[1] == "down" else 0, 0); flush()
elif sys.argv[1] == "focus":
    # No window manager under Xvfb: the top-level window under the pointer
    # is given the keyboard focus, as a window manager would on a click.
    x.XDefaultRootWindow.restype = ctypes.c_ulong
    root = ctypes.c_ulong(x.XDefaultRootWindow(d)); r = ctypes.c_ulong(); c = ctypes.c_ulong(); i = ctypes.c_int()
    x.XQueryPointer(d, root, ctypes.byref(r), ctypes.byref(c), ctypes.byref(i), ctypes.byref(i), ctypes.byref(i), ctypes.byref(i), ctypes.byref(ctypes.c_uint()))
    x.XSetInputFocus(d, c if c.value else ctypes.c_ulong(1), 1, ctypes.c_ulong(0)); flush()
elif sys.argv[1] == "key":
    # "Control_L+Shift_L+j": each held in turn, the last pressed, all let go.
    kcs = [x.XKeysymToKeycode(d, x.XStringToKeysym(k.encode())) for k in sys.argv[2].split("+")]
    for kc in kcs: t.XTestFakeKeyEvent(d, kc, 1, 0); flush()
    for kc in reversed(kcs): t.XTestFakeKeyEvent(d, kc, 0, 0); flush()
else:
    for ch in sys.argv[2]:
        ks = x.XStringToKeysym(ch.encode()); kc = x.XKeysymToKeycode(d, ks)
        t.XTestFakeKeyEvent(d, kc, 1, 0); flush(); t.XTestFakeKeyEvent(d, kc, 0, 0); flush()
