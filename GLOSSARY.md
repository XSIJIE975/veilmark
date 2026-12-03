# Glossary

Canonical terms for VeilMark. Implementation details live in the ADRs and
format specification, not here.

## Watermark

**Blind watermark** — A mark hidden in an image that can be read without the
original image, only with the keys that created it.

**Payload** — The bytes the embedder hides: an opaque identifier, never
personal data. 1 to 256 bytes.

**Envelope** — The payload wrapped with a sync word, a format version, a
length field and a CRC, so a reader can tell *valid* from *garbage*.

**Payload class** — One of the fixed envelope sizes (8, 16, …, 256 bytes of
payload). The embedder picks the smallest class that fits; the extractor
tries them in order. Smaller class ⇒ more repeats per bit ⇒ more robust.

**Embedding** — Writing a payload into an image. The output is visually
indistinguishable from the input at normal viewing sizes.

**Extraction** — Reading a payload back from an image, with no access to the
original.

**Detection** — The extractor's verdict that a valid watermark is present
(envelope decoded and CRC matched). A clean image is *not detected*; it never
yields a random payload.

**Confidence** — How firmly each block sits on its lattice point, averaged
over the image. 1.0 is pristine; values below ~0.3 indicate heavy damage.

## Signal structure

**Block** — A 4×4 patch of the low-frequency sub-band. Each block carries one
coded bit in each of the three colour planes.

**Capacity** — The number of blocks in an image; the ceiling on coded bits.

**Low-frequency sub-band (LL)** — The coarse half-resolution image produced
by the first wavelet step. Where the watermark lives, because that is what
survives compression and resizing.

**Singular values (s0, s1)** — The two dominant "gains" of a block after the
frequency shuffle. Their magnitudes encode the bit.

**Lattice / step (d1, d2)** — The grid of allowed singular values. Bit 0 sits
at a quarter step, bit 1 at three quarters.

**QIM (quantisation index modulation)** — The rule that snaps s0 and s1 to the
lattice point of the desired bit.

**Dither** — A secret per-block offset of the lattice. Without it every block
shares the same grid, and a compressor's quantiser can align with that grid
across the whole image at once (see dead zone). With it, alignment errors are
independent per block and averaging/error correction can absorb them.

**Dead zone** — A quality setting of an attack at which a *whole image* flips
a large fraction of its bits at once, while lower-quality settings do not.
Caused by global lattice alignment; eliminated by the dither.

**Soft value** — A per-block reading in [−0.5, 0.5]: sign is the bit,
magnitude is the margin. Averaged across repeats before decoding.

**Hard decision** — Reducing a soft value to a plain bit. Used only inside
the decoder as a last step.

## Coding

**Coded bit** — An output bit of the convolutional code. The image carries
coded bits, not payload bits.

**Convolutional code** — The rate-½ error-correcting code that turns envelope
bits into coded bits; decoded with soft decisions (Viterbi).

**CRC** — The checksum inside the envelope that makes detection reliable.

## Keys

**Block seed** — Key that derives each block's coefficient shuffle and dither
offsets. *Not* a password: it lives in client code.

**Payload seed** — Key that derives the permutation scattering coded bits
across the image. *Not* a password.

**Strength** — The lattice step sizes. Larger ⇒ more robust, more visible.
Not secret; embedder and extractor must agree.

## Attacks and recovery

**Attack** — Any processing between embedding and extraction: JPEG
re-encoding, resizing, cropping, brightness change, noise, occlusion,
rotation.

**Geometric attack** — An attack that moves pixels (crop, scale, rotate).
Breaks the block grid unless undone.

**Recovery** — Estimating the geometric transformation against the *original*
image (template matching) and inverting it before extraction. Requires the
original; without it, geometric attacks are out of scope.

**Robustness envelope** — The documented set of attacks a watermark is
guaranteed to survive, with and without recovery. See `docs/robustness.md`.

## Scope of use

**Global watermark** — Policy that watermarks every image and export a page
produces. A frontend policy, not an algorithm.

**Local watermark** — Policy that watermarks a specific asset or region.

**Region of interest (ROI)** — *Concept only; no API yet.* A rectangular
subset of blocks that would carry the payload instead of the whole image.
Fewer repeats ⇒ less robust; it would let different regions carry different
identifiers. `docs/integration.md` describes the current whole-image policy.

**Coverage policy** — The frontend rule deciding *which* images to watermark
and with which payload (typically a per-user, per-session identifier).

## Security

**Leak tracing** — What a blind watermark provides: evidence after the fact
about which copy leaked. It does not prevent copying or reading.

**White-box** — The situation of any client-side secret: an attacker with the
bundle can recover it. Seeds in the browser are white-box by nature.
