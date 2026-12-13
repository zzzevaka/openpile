//! The JSON schemas of crates/prompts as grammars for llama.cpp (GBNF). The Mac's
//! llama-server derives them itself; the library on the phone does not.

/// `card_schema(false)`.
pub const CARD: &str = r##"root ::= "{\"title\":" string ",\"description\":" string ",\"tags\":" tags "}"
tags ::= "[]" | "[" string ("," string){0,3} "]"
string ::= "\"" char* "\""
char ::= [^"\\\x00-\x1F] | "\\" ["\\/nt]
"##;

/// `reminder_schema()`: the words first, then what they mean, in this order.
pub const REMINDER: &str = r##"root ::= "{\"a\":" string ",\"b\":" string ",\"c\":" when (",\"d\":" int)? (",\"e\":" unit)? (",\"f\":" string)? (",\"g\":" string)? (",\"h\":" int)? (",\"i\":" unit)? "}"
when ::= "\"none\"" | "\"delay\"" | "\"clock\"" | "\"before\""
unit ::= "\"minute\"" | "\"hour\"" | "\"day\"" | "\"week\"" | "\"month\""
int ::= [0-9]{1,4}
string ::= "\"" char{0,80} "\""
char ::= [^"\\\x00-\x1F] | "\\" ["\\/nt]
"##;
