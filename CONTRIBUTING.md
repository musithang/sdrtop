# Contributing to sdrtop

Thank you for wanting to help. Some of the best things in sdrtop came from people
with a radio I don't own, a bug I had walked past, or a fix I didn't know was
needed: the RTL-SDR backend, the tinySA, a SoapyRemote radio that listed fine and
would not open.

This page is the short version of getting a change in: a few rules, and a
checklist. The rules sdrtop is built on are
[the ten in POLICY.md](POLICY.md), one sentence each, and where a rule here
leans on one of them, it links to it.

Everyone here follows the [Code of Conduct](CODE_OF_CONDUCT.md).

---

## Ask first, for anything big

**Small things, just send them.** A bug fix, a typo, a wrong sentence in the
docs, a report from your radio: open the pull request or the issue, no need to
ask.

**Anything bigger, open an issue first.** A new panel, a decoder, a device
backend, a new dependency, or anything that changes what a measurement means. Say
what you want to build and roughly how, and wait until we have agreed on it
before you start.

This isn't gatekeeping. The worst outcome for both of us is you spending a week
on something good that I then can't merge. Ten minutes in an issue prevents
that, and I would much rather say "yes, and here's how" at the start than
"sorry" at the end.

---

## Where to start

There are two things in this repository. **[Monas](monas/README.md)** is the
engine, which does the measuring, and **sdrtop** is the terminal, which does the
showing. You can work on either and never open the other.

| You want to change | It lives in | Test just that |
|---|---|---|
| A panel, a key, a theme, the menu | `crates/sdrtop` | `cargo test -p sdrtop --locked` |
| A filter, a demodulator, a decoder | its own `crates/monas-*` | `cargo test -p monas-ft8 --locked`, or whichever it is |
| A radio, the workers, what the engine knows | `crates/monas` | `cargo test -p monas --locked` |
| The HTTP API and the WebSocket | `crates/monasd` | `cargo test -p monasd --locked` |
| An experiment made with any of it | [`research/`](research/) | its own page says how |

None of those tests needs a radio. The engine and monasd don't need the sound
headers either; only the terminal makes noise.

**For the engine,** you never have to start the terminal. Run monasd and ask it
([Try it](monas/README.md#try-it)), and read
[from the antenna to the screen](user_docs/monas/signal-path.md) for the road a
sample takes. A number that both the screen and the API show is decided once, in
`crates/monas/src/engine/view/`. Add it there, not in a panel, or the two will
sooner or later disagree about it, politely and in public.

**For the terminal,** a panel draws what the engine already worked out and
measures nothing itself. If the number you need isn't there yet, that part of
the change belongs to the engine. Both halves in one pull request is fine; most
features here are exactly that.

**For the API,** two tests are waiting for you, and they mean well. One keeps
[the reference](user_docs/api.md) written from the code:
`MONAS_WRITE_API=1 cargo test -p monasd api_reference` writes it anew. The other
fails when a field or a command that was already released goes missing or changes
its type. That one has no magic word. It means somebody's script would break, so
tell me in the issue first.

Wherever you end up, read the comment at the top of the module before you change
it. It says why the thing is built the way it is, which is usually a longer
story than what it does.

---

## The rules

### 1. sdrtop decodes signals itself

Every part of the signal chain is written in this repository: filters,
oscillators, demodulators, symbol timing, CRCs, protocol decoders. The
`monas-*` crates under `crates/` are ours, and they are where it is written.
Two outside crates are the only exceptions, and both are named in
[the honest ledger](user_docs/monas/demodulator.md#the-honest-ledger):

- `rustfft`, for the forward FFT
- `num-complex`, for the complex number type

No other outside crate does signal processing or decoding here. Not in the app, and not
in the tests either. A reference to test against is written from the
specification itself, the way the Bluetooth receiver is held to a reference
transmitter and tester built from the Bluetooth SIG's own test documents.

This is the rule that matters most, and the easiest one to break with good
intentions. sdrtop is a measuring instrument. When one of its readings disagrees
with your bench equipment, the answer has to be a paragraph about what our code
does, not a link to somebody else's issue tracker. A library can be excellent and
still not be ours. It makes sdrtop slower to build, and that is the price.

Where a new decoder goes: if it needs no state, no radio and no threads (plain
data in, plain data out), it is a `monas-*` crate of its own, built on
`monas-dsp` and on no other decoder; the worker that feeds it blocks and writes
what it found stays in `crates/monas`. If that sounds like a lot of crates, it
is, and the compiler now tells you when one reaches for something it shouldn't,
which saves us both an awkward review.

### 2. A new dependency needs an issue first

Any new outside crate, in `[dependencies]`, `[dev-dependencies]` or
`[build-dependencies]`, is agreed in an issue before the pull request. The answer
is usually no, and yes only when there is genuinely no other way to do the job. A
crate that does signal processing or decoding is already answered by rule 1.

### 3. Never invent a number

If sdrtop cannot measure something or ask the device for it, the screen says so
and stops. No plausible default, no zero standing in for "unknown", no estimate
wearing a measurement's label. A field the data does not carry is blank, and
every label names what was actually measured. A plausible number is the worst
thing a measurement tool can produce. ([Rule Two](POLICY.md#two))

### 4. Say what you tested, and on what

A claim about hardware needs the hardware. Write down the radio, its firmware,
the host, the sample rate and what you did. Code written from a datasheet or a
specification and never run on a real device is welcome, as long as it says so,
on screen and in the docs. Reasoned and verified are different words, and sdrtop
keeps them apart. ([Rule One](POLICY.md#one), and
[the marked exception](POLICY.md#the-marked-exception) for how SoapySDR does it)

### 5. The docs change with the code

If someone using sdrtop can see the change, the same pull request updates
[`user_docs/`](user_docs/README.md) and adds a line under `## [Unreleased]` in
[CHANGELOG.md](CHANGELOG.md). Each fact lives on one page and the others link to
it, so edit the page that owns the topic instead of explaining it a second time
somewhere else. ([Rule Six](POLICY.md#six))

You don't have to write like the rest of the docs. Clear and correct is enough,
and I'll tune the wording before a release.

Leave the version number, the changelog's version headings and the release files to me.
They belong to [the release](RELEASING.md).

### 6. What sdrtop does not do

No transmit, yet. It is planned for later; as with any substantial change,
agree on it in an issue before sending a pull request.

### 7. AI help is fine, if you say so

Use whatever tools help you. This project is built with them too
([CREDITS.md](CREDITS.md)). Say so in the pull request, and make sure you
understand and have run every line you send. In review, you are the one
answering for it.

---

## Before you open the pull request

Run what CI runs. All four should pass:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo +1.88 check --workspace --locked --all-targets   # the oldest Rust sdrtop supports
```

While you work, testing the crate you're in is enough
([Where to start](#where-to-start)); the whole set is for the end.

And check these by hand:

- [ ] New `.rs` files start with the line every other file has:
      `// SPDX-License-Identifier: GPL-3.0-or-later`
- [ ] Commits look like the rest of the history: `type(scope): what it does`,
      lowercase, for example
      `fix(soapy): keep the remote address in the open markup`. The body says why.
- [ ] After bringing `main` into your branch, no conflict marker is left
      behind: `git grep -n -E '^(<<<<<<<|>>>>>>>)( |$)|^=======$'` prints
      nothing. CI fails on one, wherever it is.
- [ ] One topic per pull request. A big change goes in as a few smaller ones,
      each working on its own.
- [ ] The description says what changed, why, and how you tested it.
- [ ] No new dependency, or the issue where we agreed on it is linked.
- [ ] Docs and changelog are updated (rule 5).
- [ ] AI assistance is mentioned, if you used it (rule 7).

---

## Bugs, and reports from your radio

An issue is a contribution too. For a bug,
[Getting help](user_docs/troubleshooting.md#getting-help) lists what to include.
The log file matters most.

If you run sdrtop on a radio nobody here owns, please tell me how it went,
working or not. "It works, here is what it reported" is as useful to me as a
crash, and it is how a grey row in the hardware table turns green.

Found a security problem? Not in a public issue, please. See
[SECURITY.md](SECURITY.md).

---

## What happens next

I review every pull request myself, in my spare time, so give it a few days. If
something can't be merged as it is, I'll say why and which parts can be kept.
Everyone whose work is merged is named in [CREDITS.md](CREDITS.md).

## License

sdrtop is [GPL-3.0-or-later](LICENSE), and anything you contribute is under the
same license.

Thank you. 📻
