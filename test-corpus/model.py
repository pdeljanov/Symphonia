"""Types shared by the case lists, and the lavfi sources the files are encoded from."""

from __future__ import annotations

from dataclasses import dataclass, field

DEFAULT_DURATION = 1.0

SOURCE_MIX = "mix"
SOURCE_NOISE = "noise"
SOURCE_SILENCE = "silence"
SOURCE_CLICKS = "clicks"
SOURCE_SQUARE = "square"
SOURCE_QUIET = "quiet"
SOURCE_CLIP = "clip"
SOURCE_SWEEP = "sweep"
SOURCE_DC = "dc"
SOURCE_SAME = "same"

# Sources that stress an encoder and decoder in different ways, for the codecs with many code paths.
STRESS_SOURCES = [SOURCE_CLICKS, SOURCE_SQUARE, SOURCE_QUIET, SOURCE_CLIP, SOURCE_SWEEP, SOURCE_NOISE,
                  SOURCE_SILENCE, SOURCE_DC, SOURCE_SAME]

TAGS = ["-metadata", "title=Test Title", "-metadata", "artist=Test Artist", "-metadata", "album=Test Album",
        "-metadata", "date=2024", "-metadata", "genre=Test", "-metadata", "track=3"]

VIDEO_SOURCE = "testsrc=s=64x64:r=5"
COVER_ARGS = ["-c:v", "mjpeg", "-pix_fmt", "yuvj420p", "-disposition:v", "attached_pic"]

POST_TRUNCATE = "truncate"
POST_HEADER = "header"
POST_EMPTY = "empty"
POST_PREPEND_JUNK = "prepend-junk"
POST_APPEND_JUNK = "append-junk"
POST_CONCAT = "concat"


@dataclass(frozen=True)
class Post:
    """A change to the encoded bytes: damage, junk around the stream, or chaining files."""

    kind: str
    amount: float = 0.0
    names: tuple[str, ...] = ()


@dataclass(frozen=True)
class Case:
    """One file: the source signal and the ffmpeg output arguments that encode it."""

    group: str
    name: str
    channels: int
    rate: int
    args: tuple[str, ...]
    source: str = SOURCE_MIX
    duration: float = DEFAULT_DURATION
    note: str = ""
    second: tuple[str, int, int] | None = None
    video: bool = False
    post: Post | None = None


@dataclass(frozen=True)
class Group:
    key: str
    title: str
    description: str
    cases: list[Case] = field(default_factory=list)


def case(group: str, name: str, ch: int, rate: int, *args: str, **kw) -> Case:
    return Case(group, name, ch, rate, tuple(args), **kw)


def lavfi_source(kind: str, channels: int, rate: int, duration: float) -> str:
    """A deterministic lavfi audio source."""
    if kind == SOURCE_SILENCE:
        layout = {1: "mono", 2: "stereo"}.get(channels, f"{channels}c")
        return f"anullsrc=r={rate}:cl={layout}:d={duration}"

    nyquist = rate / 2
    exprs = []
    for ch in range(channels):
        # Identical channels (a mono file stored as stereo) exercise stereo coding tools.
        index = 0 if kind == SOURCE_SAME else ch
        base = 220 + index * 55
        mix = (f"0.35*sin(2*PI*{base}*t)*(0.6+0.4*sin(2*PI*3*t))"
               f"+0.2*sin(2*PI*({base * 3}+4*sin(2*PI*5*t))*t)"
               f"+0.08*sin(2*PI*{base * 11}*t)*sin(2*PI*0.7*t)"
               f"+0.02*(random({index})*2-1)")
        if kind == SOURCE_NOISE:
            exprs.append(f"0.5*(random({ch})*2-1)")
        elif kind == SOURCE_CLICKS:
            exprs.append(f"if(lt(mod(t+{ch}*0.013,0.05),0.0004),0.9,0.01*sin(2*PI*{base}*t))")
        elif kind == SOURCE_SQUARE:
            exprs.append(f"if(gt(sin(2*PI*{base * 2}*t),0),0.5,-0.5)")
        elif kind == SOURCE_QUIET:
            exprs.append(f"0.001*({mix})")
        elif kind == SOURCE_CLIP:
            exprs.append(f"clip(4*sin(2*PI*{base}*t),-1,1)")
        elif kind == SOURCE_SWEEP:
            slope = (nyquist - 20) / (2 * max(duration, 0.1))
            exprs.append(f"0.5*sin(2*PI*(20*t+{slope}*t*t))")
        elif kind == SOURCE_DC:
            exprs.append(f"0.3+0.2*sin(2*PI*{base}*t)")
        else:
            exprs.append(mix)
    return f"aevalsrc='{'|'.join(exprs)}':s={rate}:d={duration}"
