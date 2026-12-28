# Fonts

[Open Sans](https://github.com/googlefonts/opensans) and
[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono), both under the SIL Open Font License.

These files only have Latin, Greek and Cyrillic letters, and no ligatures. For other letters, the
program uses the fonts of the system. They were made with fonttools, for the weights 400 and 600:

```text
fonttools varLib.instancer OpenSans.ttf wght=400 wdth=100 -o open-sans.ttf
pyftsubset open-sans.ttf --layout-features=kern,mark,mkmk,ccmp,locl --name-IDs='*' --unicodes=U+0020-007E,U+00A0-024F,U+0300-036F,U+0370-03FF,U+0400-052F,U+1E00-1EFF,U+2000-206F,U+20A0-20BF,U+2100-2122,U+2190-2193,U+2212,U+2264-2265
```

JetBrains Mono has no `wdth`, and is made without `kern`.
