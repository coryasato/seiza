// Written by the crate's fixture test (`crate/src/frame/fixture.rs`); never
// edit it by hand. Every JSON value the app sends the page, each option
// set and each Rust enum's every variant, held to the page's types by
// `tsc` (`just tycho lint`). Written again with
// `TYCHO_FIXTURE=write cargo test -p tycho --lib frame::fixture`.
// Nothing imports it: it is read by the type check alone.

import type { App } from './core.ts';
import type { PageCounts } from '../trust.ts';
import type { Room } from './export.ts';
import type { CellRows, Completion, Footing, FrameState, GroupWords, NestedLevel, NestedShown, NestedStep, NestedText, NestedValue, NestedValues, Origin, PeriodWords, ReadSettings, RowValues, SettingsView, SheetSettings, SpreadLine, TablePress, TaskFacts, ViewFacts } from './state.ts';

export const frame = {
  "engine": {
    "state": "ready",
    "text": "DuckDB ready",
    "retry": true
  },
  "file": {
    "name": "launches.parquet",
    "sample": true,
    "facts": "Parquet · 71,431 rows · 46 columns · 1.8 MB",
    "rows": 71431,
    "load": "Read 3 of 9 chunks",
    "credit": "GCAT, Jonathan McDowell",
    "remote": {
      "host": "example.com",
      "shown": "example.com/data/launches.parquet",
      "read": 6200000,
      "size": 412000000,
      "status": "Read from example.com · 6.2 MB · the file is 412 MB",
      "soFar": "6.2 MB so far · the file is 412 MB",
      "fragment": "#url=https://example.com/data/launches.parquet",
      "learns": "example.com learns your address.",
      "footer": 1200000
    },
    "notes": [
      {
        "text": "A column shown as text",
        "error": true
      }
    ],
    "read": {
      "rows": [
        {
          "label": "Dates",
          "value": "Day first · by you"
        }
      ],
      "foot": "Read 71,431 rows."
    },
    "editor": {
      "title": "Read orders.csv differently",
      "settings": {
        "delimiter": "semicolon",
        "firstRow": "names",
        "dates": "day first",
        "numbers": "decimal comma",
        "asText": [
          "order_id"
        ],
        "asNumbers": [
          "postal_code"
        ]
      },
      "columns": [
        {
          "name": "order_id",
          "text": true,
          "kind": "text"
        }
      ],
      "datesHint": "Day first reads 03/10/2026 as 3 October.",
      "numbersHint": "1.234,5 is one thousand and more.",
      "textHint": "For a column read as another type.",
      "asNumbersHint": "For a column of numbers Tycho kept as text.",
      "anewColumns": "Chosen again after the read.",
      "cost": "Reads the whole file again.",
      "anewDelimiter": "A new delimiter reads every column again.",
      "anewFirstRow": "The first row read as data renames the columns."
    },
    "sheet": {
      "name": "Orders",
      "place": "1 of 4",
      "sheets": [
        {
          "name": "Returns",
          "note": "3 views",
          "open": true,
          "pressable": true,
          "command": "read sheet \"Returns\""
        }
      ],
      "foot": "One sheet is open at a time."
    },
    "sheetEditor": {
      "title": "Read the sheet \"Orders\" with",
      "header": 4,
      "headerLabel": "Header row, by the sheet's row number",
      "heads": [
        {
          "row": 4,
          "text": "Row 4 holds: order_id, region"
        }
      ],
      "listed": 70,
      "last": 2000,
      "headEmpty": "That row holds nothing.",
      "headFar": "Read when you press.",
      "noHeader": "Every row is data.",
      "asText": [
        "zip"
      ],
      "asNumbers": [
        "amount"
      ],
      "asDates": [
        "due"
      ],
      "columns": [
        {
          "name": "due",
          "kind": "text",
          "numbersHint": "\"due\" holds no numbers.",
          "datesHint": "1 of the 1,996 cells of \"due\" isn't a date."
        }
      ],
      "textHint": "Text keeps every value as written.",
      "loadingHint": "Known once the sheet is read.",
      "anewColumns": "After the new header row is read",
      "cost": "Reads the sheet again.",
      "anew": "Reads the sheet anew."
    }
  },
  "busy": "url",
  "coming": "launches.parquet",
  "ask": {
    "kind": "link",
    "lead": "A link brought you here to open",
    "title": "Let this page read files from other sites?",
    "detail": "Tycho connects to nothing but itself until you allow it, and the page reloads when you do. Until you turn it off, the page can read from any site you open a file from. example.com will see your network address and which parts of the file are read.",
    "foot": "Nothing is asked of example.com until you allow it",
    "allow": "Allow, and open the file",
    "notNow": "Not now",
    "name": "launches.parquet",
    "host": "example.com",
    "shown": "https://example.com/data/launches.parquet",
    "fragment": "#https://example.com/data/launches.parquet"
  },
  "footer": {
    "ask": 2,
    "bytes": 1200000,
    "title": "Read its footer?",
    "detail": "Its footer is 1.2 MB.",
    "allow": "Read about 1.2 MB",
    "notNow": "Not now",
    "foot": "example.com learns your address."
  },
  "opening": "Opening launches.parquet from example.com",
  "refused": {
    "title": "Couldn't open it",
    "detail": "The host refused.",
    "detailPhone": "Refused.",
    "restart": true
  },
  "message": {
    "text": "Loading",
    "error": true
  },
  "notice": {
    "id": 3,
    "text": "Not enough memory.",
    "tone": "error",
    "button": "What it holds",
    "restart": true,
    "fetch": true,
    "asked": {
      "ask": 4,
      "bytes": 318000000
    },
    "tryNow": true,
    "trying": true,
    "probe": true,
    "forget": true,
    "held": true,
    "link": true,
    "read": true,
    "quiet": true
  },
  "panel": true,
  "log": {
    "entries": [
      {
        "id": 1,
        "command": "filter mass_kg >= 1000",
        "words": "Filter mass_kg to at least 1,000",
        "reply": "29,118 rows",
        "replyKind": "rows",
        "values": [
          {
            "value": "Payload",
            "count": "12,031",
            "share": "16.8%"
          }
        ],
        "origin": "typed",
        "at": 1765000000000.0,
        "back": true,
        "rereads": true,
        "view": 1,
        "said": [
          {
            "column": "postal_code",
            "text": "postal_code is a column of zeros read as text.",
            "button": "Read as numbers",
            "action": "numbers"
          }
        ],
        "read": [
          "postal_code read as numbers."
        ],
        "wrote": [
          "\"apogee_km\": 51 values written as text (Infinity)"
        ],
        "saveAgain": "Kept for this session."
      }
    ],
    "opening": 1,
    "current": 1,
    "undo": "Undo: Read mag as text. The file is read again."
  },
  "answer": {
    "seq": 1,
    "ask": 1,
    "kind": "answer",
    "text": "The most common values",
    "steps": [
      "Filter"
    ],
    "error": true,
    "values": [
      {
        "value": "Payload",
        "count": "12,031",
        "share": "16.8%"
      }
    ],
    "sentence": {
      "heading": "Tycho reads commands, not sentences",
      "body": "There's no model here, so nothing can interpret this. Your own assistant can: copy the context for it, ask it your question, and paste back the action it writes.",
      "context": "The context holds the column names, their types, and number and date ranges. No cell text."
    },
    "out": true,
    "notice": 4
  },
  "active": {
    "row": 5,
    "column": 2
  },
  "rows": "4294967297.3",
  "rowCount": 1200,
  "columns": [
    {
      "index": 2,
      "name": "mass kg",
      "drawn": "mass kg",
      "typed": "\"mass kg\"",
      "type": "number",
      "dataType": "DOUBLE",
      "pinned": true,
      "hidden": false,
      "unsortable": "tags holds lists: there's no order to sort them by."
    }
  ],
  "tools": {
    "filters": [
      {
        "column": 2,
        "op": ">=",
        "words": "is at least",
        "period": "year",
        "values": [
          "1000"
        ],
        "line": "filter \"mass kg\" >= 1000",
        "remove": "clear filter \"mass kg\"",
        "waiting": true
      }
    ],
    "sort": {
      "column": 2,
      "direction": "asc",
      "words": "smallest first",
      "waiting": true
    },
    "shown": 29118,
    "counting": true,
    "rebuilding": true,
    "unsortable": "A file still loading can't be sorted.",
    "grouped": {
      "keys": "launch_date by year · country",
      "keyCount": 2,
      "values": "count · sum(mass_kg)",
      "across": "orbit",
      "shade": true,
      "from": "from All rows, 1 filter",
      "groups": 10,
      "reading": true,
      "showAll": true,
      "behind": 71431
    },
    "groupable": true,
    "failed": true,
    "waiting": true,
    "unbuilt": true,
    "toCome": true,
    "rest": {
      "label": "Not rebuilt",
      "note": "Try again"
    },
    "rebuild": {
      "label": "Rebuilding",
      "note": "DuckDB stopped"
    }
  },
  "find": {
    "term": "Soyuz",
    "text": "3 of 18",
    "error": true,
    "stepping": true,
    "landed": true,
    "opens": 1
  },
  "profiles": [
    {
      "column": "mass kg",
      "stage": "exact",
      "line": "every row",
      "error": true,
      "reading": true,
      "bins": [
        3,
        9,
        4
      ],
      "sampled": true,
      "range": [
        "0",
        "22,000"
      ],
      "top": [
        {
          "value": "Payload",
          "shown": "Payload",
          "count": 12031,
          "words": "12,031 · 16.8%"
        }
      ],
      "topLine": "the 6 most common of 1,985 values",
      "held": {
        "kind": "lengths",
        "line": "0 to 12 items, half have 3 or fewer"
      },
      "figures": [
        {
          "label": "Nulls",
          "value": "0.3%"
        }
      ],
      "note": "Read from a sample.",
      "lead": {
        "text": "87 values repeat · find duplicates",
        "repeats": true
      },
      "previewLine": "from the profile of the 29,118 rows in view",
      "previewRange": [
        "1957",
        "2026"
      ],
      "values": [
        {
          "value": "Payload",
          "shown": "Payload",
          "count": 12031,
          "words": "12,031 · 16.8%"
        }
      ],
      "ask": {
        "ask": 4,
        "bytes": 318000000,
        "line": "Reading every row fetches about 318 MB.",
        "button": "Read 318 MB"
      },
      "first": "First appears at row 48,201; empty before."
    },
    {
      "column": "mass kg",
      "stage": "exact",
      "line": "every row",
      "error": true,
      "reading": true,
      "bins": [
        3,
        9,
        4
      ],
      "sampled": true,
      "range": [
        "0",
        "22,000"
      ],
      "top": [
        {
          "value": "Payload",
          "shown": "Payload",
          "count": 12031,
          "words": "12,031 · 16.8%"
        }
      ],
      "topLine": "the 6 most common of 1,985 values",
      "held": {
        "kind": "keys",
        "keys": [
          {
            "value": "Payload",
            "shown": "Payload",
            "count": 12031,
            "words": "12,031 · 16.8%"
          }
        ],
        "rows": 71431,
        "line": "its 4 keys, by the rows that hold them"
      },
      "figures": [
        {
          "label": "Nulls",
          "value": "0.3%"
        }
      ],
      "note": "Read from a sample.",
      "lead": {
        "text": "87 values repeat · find duplicates",
        "repeats": true
      },
      "previewLine": "from the profile of the 29,118 rows in view",
      "previewRange": [
        "1957",
        "2026"
      ],
      "values": [
        {
          "value": "Payload",
          "shown": "Payload",
          "count": 12031,
          "words": "12,031 · 16.8%"
        }
      ],
      "ask": {
        "ask": 4,
        "bytes": 318000000,
        "line": "Reading every row fetches about 318 MB.",
        "button": "Read 318 MB"
      },
      "first": "First appears at row 48,201; empty before."
    }
  ],
  "nullShares": {
    "mass_kg": "0.3% null"
  },
  "views": [
    {
      "id": 1,
      "name": "by orbit 2",
      "number": 2,
      "kind": "group",
      "pivot": true,
      "fixed": true,
      "renamed": true,
      "current": true,
      "from": 0,
      "error": "Couldn't make its rows.",
      "reading": true,
      "line": "10 groups · from object_type = Payload",
      "rows": "1,364 rows",
      "size": "948 MiB",
      "answer": {
        "head": "No value repeats",
        "code": "duplicates name",
        "text": "Every name is its own."
      },
      "waiting": true,
      "clock": true
    }
  ],
  "holds": {
    "memory": {
      "used": "1,204",
      "of": "2,918 MiB",
      "text": "1,204 of 2,918 MiB",
      "share": 0.4099999964237213,
      "full": true,
      "note": "What fits in what's left is built."
    },
    "built": [
      {
        "id": 1,
        "name": "by orbit",
        "kind": "rows",
        "pivot": true,
        "what": "its groups",
        "size": "948 MiB",
        "fixed": true
      }
    ],
    "builtTotal": "948 MiB",
    "rows": [
      {
        "label": "The file",
        "value": "1.7 MiB",
        "note": "Read where it lies."
      }
    ],
    "freeing": "Close a view to free its memory.",
    "freeingRestart": "Restarting DuckDB frees everything."
  },
  "tasks": [
    {
      "id": 1,
      "kind": "export",
      "view": 1,
      "label": "Export launches.csv",
      "rows": 71431,
      "estimate": 64000000,
      "running": true,
      "started": 1200.5,
      "waiting": "Waits for the sort",
      "reads": "Reads the 71,431 rows in view.",
      "making": true,
      "stoppable": true,
      "stopping": true,
      "progress": {
        "done": 4,
        "whole": 8
      },
      "asks": "Read 318 MB",
      "asked": {
        "ask": 4,
        "bytes": 318000000
      }
    }
  ],
  "tasksHead": "1 running · 1 waiting, one at a time",
  "recovery": {
    "state": "reading",
    "label": "Reading the file again",
    "note": "DuckDB stopped.",
    "progress": {
      "share": 0.4000000059604645,
      "read": "40 of 100 MB"
    }
  },
  "readNews": {
    "id": 2,
    "text": "Reading the file again."
  },
  "reopen": "fetch",
  "restart": {
    "asks": "Restart DuckDB?",
    "starting": "Starting DuckDB",
    "unanswered": "The sort hasn't answered for 30 s."
  },
  "totals": [
    {
      "text": "1.2e9",
      "exact": "1234567890.5",
      "rounded": true,
      "end": true,
      "muted": true
    }
  ],
  "rowHeight": 30.0,
  "readout": {
    "head": "3 rows · 99 cells",
    "steady": "3 rows",
    "cell": "Payload, object_type, row 6",
    "counts": [
      "16 numbers"
    ],
    "figures": [
      {
        "name": "Sum",
        "text": "1.2e9",
        "exact": "1234567890.5"
      }
    ],
    "reading": true,
    "wait": "Read once the file is loaded",
    "ask": {
      "ask": 4,
      "bytes": 318000000,
      "line": "Reading every row fetches about 318 MB.",
      "button": "Read 318 MB"
    }
  },
  "export": {
    "csv": {
      "name": "launches.csv",
      "line": "29,118 rows · about 8 MB · A spreadsheet opens it",
      "refused": "Not enough room on this device.",
      "facts": [
        "29,118 rows"
      ],
      "refusal": {
        "line": "Too large for this window",
        "title": "Too large to save here",
        "body": "A private window keeps at most 1 GB."
      }
    },
    "xlsx": {
      "name": "launches.xlsx",
      "line": "29,118 rows · about 8 MB · A spreadsheet opens it",
      "refused": "Not enough room on this device.",
      "facts": [
        "29,118 rows"
      ],
      "refusal": {
        "line": "Too large for this window",
        "title": "Too large to save here",
        "body": "A private window keeps at most 1 GB."
      }
    },
    "parquet": {
      "name": "launches.parquet",
      "line": "29,118 rows · about 8 MB · A spreadsheet opens it",
      "refused": "Not enough room on this device.",
      "facts": [
        "29,118 rows"
      ],
      "refusal": {
        "line": "Too large for this window",
        "title": "Too large to save here",
        "body": "A private window keeps at most 1 GB."
      }
    },
    "jsonl": {
      "name": "launches.jsonl",
      "line": "29,118 rows · about 8 MB · A spreadsheet opens it",
      "refused": "Not enough room on this device.",
      "facts": [
        "29,118 rows"
      ],
      "refusal": {
        "line": "Too large for this window",
        "title": "Too large to save here",
        "body": "A private window keeps at most 1 GB."
      }
    },
    "refused": "DuckDB is restarting.",
    "writing": [
      1
    ],
    "asking": "An export is being written. Stop it?",
    "news": [
      1,
      "Saved launches.csv"
    ]
  },
  "rowsAsk": {
    "ask": 5,
    "line": "Showing these rows fetches about 70 MB.",
    "screen": "This screen (about 70 MB)",
    "screenBytes": 70000000,
    "viewBytes": 980000000,
    "view": "Scroll freely (up to about 980 MB)",
    "top": 120.0,
    "at": 160.0
  },
  "trust": {
    "title": "Connections",
    "scope": "Any https site",
    "remote": true,
    "lead": "While files from the web are on, this page may send requests to any https address, and to this computer's own.",
    "fetched": {
      "label": "Fetched from tycho.seiza.io",
      "value": "1 file · 2 MiB",
      "note": "Counted by address."
    },
    "kinds": [
      {
        "label": "The sample, gcat.parquet",
        "files": "1 file",
        "size": "2 MiB"
      }
    ],
    "device": {
      "label": "Read from your device",
      "value": "61 MiB",
      "note": "orders.csv, read from the disk: no network"
    },
    "remoteRead": {
      "label": "Read from huggingface.co",
      "value": "6.2 MB · the file is 412 MB",
      "note": "A host it sends a read on to isn't known to the page, and sees your network address too."
    },
    "blocked": {
      "value": "26 connections",
      "rows": [
        {
          "host": "example.com",
          "kind": "connect",
          "count": "26×"
        }
      ],
      "more": "and 2 more sites, 2 connections"
    },
    "sent": {
      "label": "Sent",
      "value": "No figure",
      "note": "Only the requests above: Tycho's own, and the reads from huggingface.co. A page can't measure what it sends, so Tycho draws no figure."
    },
    "kept": [
      {
        "label": "Kept on this device",
        "value": "2.0 KB",
        "note": "Your browser may clear this by itself: a private window does when it closes, and Safari after seven days in which you didn't click or type here.",
        "file": "k3j2-1.csv",
        "remove": "k3j2-1.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      },
      {
        "label": "Files from the web: on",
        "value": "",
        "note": "Kept until you turn it off from the globe's menu.",
        "file": "k3j2-1.csv",
        "remove": "k3j2-1.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      },
      {
        "label": "This tab's note",
        "value": "its address",
        "note": "Gone with the file, the switch, or the tab.",
        "file": "k3j2-1.csv",
        "remove": "k3j2-1.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      },
      {
        "label": "gcat.parquet",
        "value": "5 views, 1 not open · 1.4 KB",
        "note": "Opened 2 days ago.",
        "file": "k3j2-1.csv",
        "remove": "k3j2-1.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      },
      {
        "label": "Settings",
        "value": "0.1 KB",
        "note": "The theme, the density, and which panels are open.",
        "file": "k3j2-1.csv",
        "remove": "k3j2-1.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      },
      {
        "label": "A newer Tycho's",
        "value": "0.6 KB",
        "note": "Kept by a newer Tycho, in another tab. Forget everything removes it too.",
        "file": "k3j2-1.csv",
        "remove": "k3j2-1.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      },
      {
        "label": "gcat-all-rows.csv",
        "value": "20 MiB",
        "note": "Your last export's copy, kept for Save again. Gone at the next export, the file's close, or the page's next open.",
        "file": "k3j2-2.csv",
        "remove": "k3j2-2.csv",
        "forget": "tycho:views:device:gcat.parquet",
        "forgetAll": true
      }
    ],
    "keptAll": {
      "label": "In all",
      "button": "Forget everything",
      "ask": "Forget everything kept on this device?",
      "note": "Every file's views and the settings. They can't be brought back.",
      "yes": "Forget",
      "no": "Keep"
    },
    "offline": "CSV, JSONL, and Parquet files no longer need the network.",
    "xlsx": {
      "state": "failed",
      "text": "XLSX support couldn't be loaded.",
      "button": "Try again"
    },
    "foot": "A file from this device stays in this tab, and no longer needs the network",
    "remoteNote": "A file from this device, opened here, is still read by Tycho's engine alone, but your browser no longer holds this page to tycho.seiza.io.",
    "webkit": "This browser (Safari's engine, as every browser on iPhone and iPad) may not report a connection refused inside DuckDB's worker, so those may not be counted here. Each is refused all the same.",
    "ruleTitle": "The rule, as Tycho's build writes it",
    "rule": [
      "default-src 'none';",
      "connect-src 'self'"
    ],
    "ruleWhere": "Your browser shows the one it enforces: in its developer tools, Network, the page's first request, its response headers.",
    "limits": "What the rule doesn't cover: a link you press; a browser extension or an AI agent you run here, which can read what the page shows and send it its own way; other tabs; the browser itself. And three ways out have no rule a browser enforces here (opening another page, a WebRTC connection, a connection opened ahead of a request): those are closed by Tycho's code never using them.",
    "news": {
      "id": 3,
      "text": "Blocked a connection to example.com."
    }
  },
  "keep": {
    "on": true,
    "label": "Kept on this device",
    "size": "1.4 KB",
    "note": "These 5 views are kept in this browser. Their names, filters, sorts, and hidden columns. Never the file or its rows. Drop gcat.parquet here again and they come back. Turning this off forgets them.",
    "limit": "Your browser may clear this by itself: a private window does when it closes, and Safari after seven days in which you didn't click or type here.",
    "line": "A newer Tycho kept this file's views. Reload this page to keep them here.",
    "head": "Kept by a newer Tycho",
    "error": false,
    "held": true,
    "room": "orders_2025.csv's views were forgotten to make room."
  },
  "kept": {
    "head": "Views kept on this device. Drop the file again to get them back.",
    "note": "They can't be brought back.",
    "forget": "Forget",
    "keep": "Keep",
    "files": [
      {
        "key": "tycho:views:device:gcat.parquet",
        "name": "gcat.parquet",
        "from": "device",
        "line": "5 views · opened 2 days ago",
        "ask": "Forget gcat.parquet's 5 views?"
      }
    ],
    "said": "orders_2025.csv's views were forgotten to make room."
  },
  "settings": {
    "theme": "dark",
    "density": "compact",
    "left": false,
    "right": true
  },
  "link": {
    "fragment": "#view=aeJw",
    "block": {
      "lead": "A link brought you here with a view, to open over your own file",
      "name": "Geostationary pioneers",
      "what": "Filters on \"orbit\", sorted by \"launch_date\".",
      "file": "gcat.parquet",
      "over": "It was made over",
      "hint": ": choose that file or drop it here, or one with the same columns.",
      "from": "device",
      "choose": "Choose the file…",
      "dismiss": "Dismiss the link",
      "foot": "The link holds no file: yours stays in this tab"
    },
    "refused": "This link can't be read. It may have been cut short."
  },
  "copyLink": {
    "line": "This view's filters and sort as a URL. The file isn't in it.",
    "refused": true
  },
  "keptNews": {
    "id": 2,
    "text": "gcat.parquet's 5 views are kept on this device."
  }
} satisfies FrameState;

export const press = {
  "kind": "cell",
  "rows": "4294967297.3",
  "column": {
    "index": 2,
    "name": "mass kg",
    "drawn": "mass kg",
    "typed": "\"mass kg\"",
    "type": "number",
    "dataType": "DOUBLE",
    "pinned": true,
    "hidden": false,
    "unsortable": "tags holds lists: there's no order to sort them by."
  },
  "row": 5,
  "value": "Soyuz",
  "cut": false,
  "at": {
    "x": 10.0,
    "y": 20.0,
    "width": 30.0,
    "height": 40.0
  }
} satisfies TablePress;

export const sheetSettings = {
  "header": 4,
  "asText": [
    "zip"
  ],
  "asNumbers": [
    "amount"
  ],
  "asDates": [
    "due"
  ]
} satisfies SheetSettings;

export const footing = {
  "left": 48.0,
  "cellsWidth": 900.0,
  "pad": 8.0,
  "textSize": 13.0,
  "pinned": 1,
  "columns": [
    {
      "index": 2,
      "x": 0.0,
      "width": 120.0
    }
  ]
} satisfies Footing;

export const completion = {
  "part": "column",
  "from": 7,
  "to": 9,
  "items": [
    {
      "text": "\"mass kg\"",
      "label": "mass kg",
      "detail": "DOUBLE",
      "later": true,
      "kind": "number",
      "space": true
    }
  ],
  "preview": {
    "kind": "command",
    "steps": [
      "Filter"
    ],
    "text": "Filter mass kg",
    "error": true,
    "json": "{\"filter\":{}}",
    "opens": true,
    "runsIn": {
      "view": 2,
      "line": "Runs in \"All rows\": this view is a grouping."
    },
    "holds": "The view \"All rows\" holds a filter on \"orbit\".",
    "sentence": {
      "heading": "Tycho reads commands, not sentences",
      "body": "There's no model here, so nothing can interpret this. Your own assistant can: copy the context for it, ask it your question, and paste back the action it writes.",
      "context": "The context holds the column names, their types, and number and date ranges. No cell text."
    }
  },
  "slots": [
    {
      "text": "column",
      "state": "now"
    }
  ]
} satisfies Completion;

export const rowValues = {
  "rows": "4294967297.3",
  "row": 5,
  "fields": [
    {
      "index": 2,
      "name": "launch_date",
      "drawn": "launch_date",
      "type": "time",
      "dataType": "DATE",
      "hidden": true,
      "value": "2025-01-01",
      "length": 10,
      "cut": false,
      "whole": true,
      "shown": "2025"
    }
  ]
} satisfies RowValues;

export const nestedValues = {
  "rows": "4294967297.3",
  "row": 5,
  "fields": [
    {
      "index": 2,
      "value": {
        "kind": "tree",
        "level": {
          "what": "object",
          "counted": "768 numbers",
          "opens": true,
          "from": 100,
          "lines": [
            {
              "at": 0,
              "key": "role",
              "step": [
                "role",
                0
              ],
              "value": {
                "kind": "leaf",
                "text": "Classify the ticket",
                "quoted": true,
                "more": "Show all 1,012 characters"
              }
            },
            {
              "at": 1,
              "key": "role",
              "step": [
                "role",
                0
              ],
              "value": {
                "kind": "empty",
                "counted": "no items"
              }
            },
            {
              "at": 2,
              "key": "role",
              "step": [
                "role",
                0
              ],
              "value": {
                "kind": "closed",
                "counted": "3 fields"
              }
            },
            {
              "at": 3,
              "key": "role",
              "step": [
                "role",
                0
              ],
              "value": {
                "kind": "null"
              }
            }
          ],
          "more": "Show all 768",
          "ends": [
            "-0.412",
            "0.388"
          ]
        }
      }
    }
  ]
} satisfies NestedValues;

export const nestedText = {
  "text": "Classify the ticket",
  "line": "The first 10,000 of 12,400 characters."
} satisfies NestedText;

export const nestedPath = [
  [
    "role",
    0
  ],
  3
] satisfies NestedStep[];

export const cellRows = {
  "line": "rows country = China",
  "label": "Show 1,964 rows",
  "head": "country = China · orbit = Low Earth",
  "value": "1,964",
  "foot": "Opens a view of its own."
} satisfies CellRows;

export const spreadLine = {
  "text": "24 of 402 values",
  "over": true,
  "reading": true,
  "read": true,
  "held": true
} satisfies SpreadLine;

export const periodWords = [
  {
    "period": "year",
    "label": "by year",
    "detail": "1957 to 2026",
    "cyclic": true,
    "suggested": true
  }
] satisfies PeriodWords[];

export const groupWords = {
  "count": "count of rows",
  "functions": [
    {
      "function": "sum",
      "label": "sum of",
      "takes": [
        "number"
      ]
    },
    {
      "function": "avg",
      "label": "average of",
      "takes": [
        "number"
      ]
    },
    {
      "function": "min",
      "label": "least of",
      "takes": [
        "number",
        "time"
      ]
    },
    {
      "function": "max",
      "label": "greatest of",
      "takes": [
        "number",
        "time"
      ]
    },
    {
      "function": "count",
      "label": "values in",
      "takes": [
        "number",
        "text",
        "time",
        "boolean",
        "nested"
      ]
    },
    {
      "function": "distinct",
      "label": "distinct values in",
      "takes": [
        "number",
        "text",
        "time",
        "boolean",
        "nested"
      ]
    },
    {
      "function": "median",
      "label": "median of",
      "takes": [
        "number",
        "time"
      ]
    }
  ],
  "reads": {
    "before": "Reads the 1,364 rows of ",
    "view": "All rows",
    "after": ", and opens as a view of its own."
  },
  "repeats": {
    "before": "Reads ",
    "view": "All rows",
    "after": "; the values that repeat open as a view of their own."
  },
  "oneValue": "A pivot takes one value."
} satisfies GroupWords;

export const counts = {
  "host": "tycho.seiza.io",
  "fetched": [
    {
      "path": "/assets/gcat.parquet",
      "size": 1800000.0,
      "worker": false
    }
  ],
  "blocked": [
    {
      "host": "example.com",
      "directive": "connect-src",
      "count": 26.0
    }
  ],
  "kept": [
    {
      "file": "k3j2-2.csv",
      "name": "gcat-all-rows.csv",
      "size": 20606493.0,
      "mine": true,
      "busy": false
    }
  ],
  "note": true,
  "loaded": true,
  "duckdb": 12000000.0,
  "duckdbIn": false,
  "webkit": true,
  "workerRefused": false,
  "rule": "default-src 'none'; connect-src 'self'",
  "xlsx": "failed",
  "xlsxBytes": 199680.0
} satisfies PageCounts;

export const room = {
  "free": 5000000000.0,
  "kept": 12000000.0
} satisfies Room;

export const viewSql = [
  {
    "sql": "SELECT 1"
  },
  {
    "refused": "DuckDB is restarting."
  }
] satisfies ReturnType<App['view_sql']>[];

export const contextCopy = [
  {
    "context": {
      "text": "From Tycho, for your assistant.",
      "confirmation": "Context copied: 36 columns, no cell text.",
      "unwritten": "The browser refused the clipboard. Nothing was copied."
    }
  },
  {
    "refused": "No file is open."
  }
] satisfies ReturnType<App['context']>[];

export const linkCopy = [
  {
    "link": {
      "text": "https://tycho.seiza.io/#view=aeJw",
      "confirmation": "Link copied. It holds this view's name, filters, and sort, and the file's name. Never the file.",
      "unwritten": "The browser refused the clipboard. The link wasn't copied."
    }
  },
  {
    "refused": "No file is open."
  }
] satisfies ReturnType<App['copy_link']>[];

export const variants = {
  delimiter: ["comma","semicolon","tab","pipe"] satisfies NonNullable<ReadSettings['delimiter']>[],
  support: ["none","loading","failed","in"] satisfies PageCounts['xlsx'][],
  firstRow: ["names","data"] satisfies ReadSettings['firstRow'][],
  dates: ["day first","month first","year first"] satisfies NonNullable<ReadSettings['dates']>[],
  numbers: ["decimal point","decimal comma"] satisfies NonNullable<ReadSettings['numbers']>[],
  theme: ["light","dark"] satisfies NonNullable<SettingsView['theme']>[],
  nestedWhat: ["object","list","numbers"] satisfies NestedLevel['what'][],
  nestedShown: [{"kind":"leaf","text":"Classify the ticket","quoted":true,"more":"Show all 1,012 characters"},{"kind":"empty","counted":"no items"},{"kind":"closed","counted":"3 fields"},{"kind":"null"}] satisfies NestedShown[],
  nestedValue: [{"kind":"text","lines":[{"text":"Couldn't read this value whole: IO Error.","error":true}],"press":{"label":"Read about 22 MB","bytes":22000000}},{"kind":"tree","level":{"what":"object","counted":"768 numbers","opens":true,"from":100,"lines":[{"at":0,"key":"role","step":["role",0],"value":{"kind":"leaf","text":"Classify the ticket","quoted":true,"more":"Show all 1,012 characters"}},{"at":1,"key":"role","step":["role",0],"value":{"kind":"empty","counted":"no items"}},{"at":2,"key":"role","step":["role",0],"value":{"kind":"closed","counted":"3 fields"}},{"at":3,"key":"role","step":["role",0],"value":{"kind":"null"}}],"more":"Show all 768","ends":["-0.412","0.388"]}},{"kind":"plain"}] satisfies NestedValue[],
  origin: ["drop","pick","sample","typed","pasted","click","tycho","link","device","tab"] satisfies Origin[],
  taskKind: ["group","allRows","duplicates","sort","filter","totals","export"] satisfies TaskFacts['kind'][],
  viewKind: ["rows","group"] satisfies ViewFacts['kind'][],
  part: ["none","verb","column","row","operator","value","direction","clear","text","count","period","summary"] satisfies Completion['part'][],
};
