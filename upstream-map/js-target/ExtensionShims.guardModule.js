import "/{{file}}";
if (globalThis.chrome?.extension?.getBackgroundPage() === globalThis)
    await import("{{entry}}");
