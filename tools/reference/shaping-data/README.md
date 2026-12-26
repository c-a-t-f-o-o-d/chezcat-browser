# Data of the cluster model

The three text files are unchanged copies from the folder `USE` of [microsoft/font-tools](https://github.com/microsoft/font-tools/tree/d06068439ff23fff99bfd058a5ab44a43183ecd9/USE) at commit `d06068439ff23fff99bfd058a5ab44a43183ecd9`. `source.json` has their lengths and SHA-256 values.

They supplement the Unicode categories of syllables and positions for the [general model](https://learn.microsoft.com/en-us/typography/script-development/use) that shapes many scripts, and list sequences of characters that must not be one cluster. The first file says that its values cannot be derived from the Unicode data.

`tools/generate_shaping_data.py` makes `src/text_cluster_data.rs` from them, and `--check` compares it. The generator and the code that uses the tables are original.

Copyright (c) Microsoft Corporation, MIT License. The notice is in `notices/Microsoft-font-tools-LICENSE.txt`.
