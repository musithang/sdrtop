<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/musithang/sdrtop/main/user_docs/pics/monas/monas-mark-on-dark-512.png">
    <img src="https://raw.githubusercontent.com/musithang/sdrtop/main/user_docs/pics/monas/monas-mark-on-light-512.png" alt="monas logo" width="75">
  </picture>
</p>

<h1 align="center">monas-iridium</h1>

Monas's decoder of what Iridium satellites say to everybody: their ring calls
(which satellite, which beam, and where it is) and their broadcasts (the time,
and on which sub-band a telephone may ask for a channel).

This crate is part of [Monas](https://github.com/musithang/sdrtop/blob/main/monas/README.md),
the measuring engine that [sdrtop](https://github.com/musithang/sdrtop) puts on
a terminal and `monasd` serves over HTTP. It is published so that
`cargo install sdrtop` and `cargo install monasd` can build: crates.io will
not install a program whose libraries are not on it.

It is not a library to build on yet. There is no stability promise: it
changes whenever Monas needs it to, and a version of it works with the same
version of the other `monas` crates and no other. What you can build on today
is [the API](https://github.com/musithang/sdrtop/blob/main/user_docs/api.md).
