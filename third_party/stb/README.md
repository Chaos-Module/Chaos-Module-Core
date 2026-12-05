# stb_image

`stb_image.h` v2.34 from [nothings/stb](https://github.com/nothings/stb),
commit `6b5799bae8a1fe3792691ef4b72ae26434c3e799`.

Upstream SHA-256: `dfc2aadda6295f67f677587773f25e5bf8c8ad427ed0db7c518525c91e72e020`.
The local `chaos-stack.patch` moves eight large scratch declarations to static
storage, keeping deep PNG decode calls off the small UI stack. After applying the stack patch, strip trailing whitespace from the header;
this normalizes two upstream lines. There are no
algorithm changes. The wrapper atomically rejects reentrant/concurrent calls;
only the checked native UI owner calls it. Compile-time ARM stack reports
reduce the largest decoder frame from 4112 to 1200 bytes.

We select the MIT alternative. The original dual license is retained in
`LICENSE` and at the end of the header. Chaos remains Apache-2.0; this file is
not relicensed. `core/native/image_decode.c` configures memory-only PNG/JPEG/BMP,
no SIMD, TLS, HDR, stdio or floating-point conversion. Its allocator limits
temporary bytes; Core owns the final image descriptor and pixel lifetime.

Security boundary: native same-address-space code, not a sandbox. The upstream
decoder's limitations still apply. Encoded size, dimensions, pixel count and
allocator budget are checked independently; malformed/unsupported data returns
an error. Firmware and restricted legacy implementations were not used as the
decoder source.
