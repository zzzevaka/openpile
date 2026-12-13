//! The JSON schemas of crates/prompts as grammars for llama.cpp (GBNF). The Mac's
//! llama-server derives them itself; the library on the phone does not.
//! Spaces and new lines are allowed where the model likes to put them: forced to do without,
//! it leaves out words it would have quoted.

/// `card_schema(false)`, but with a tag at least: left the choice, Qwen gives none while there are no tags yet.
pub const CARD: &str = r##"root ::= "{" s "\"title\":" s string "," s "\"description\":" s string "," s "\"tags\":" s tags s "}"
tags ::= "[" s string ("," s string){0,3} s "]"
string ::= "\"" char* "\""
char ::= [^"\\\x00-\x1F] | "\\" ["\\/nt]
s ::= "" | " " | "\n" " "{0,4}
"##;

/// `reminder_schema()`: the words first, then what they mean, in this order.
pub const REMINDER: &str = r##"root ::= "{" s "\"a\":" s string "," s "\"b\":" s string "," s "\"c\":" s when ("," s "\"d\":" s int)? ("," s "\"e\":" s unit)? ("," s "\"f\":" s string)? ("," s "\"g\":" s string)? ("," s "\"h\":" s int)? ("," s "\"i\":" s unit)? s "}"
when ::= "\"none\"" | "\"delay\"" | "\"clock\"" | "\"before\""
unit ::= "\"minute\"" | "\"hour\"" | "\"day\"" | "\"week\"" | "\"month\""
int ::= [0-9]{1,4}
string ::= "\"" char{0,80} "\""
char ::= [^"\\\x00-\x1F] | "\\" ["\\/nt]
s ::= "" | " " | "\n" " "{0,4}
"##;
