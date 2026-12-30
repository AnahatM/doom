if exists('b:current_syntax') | finish | endif
syn keyword doomKeyword module import needs fn pub struct let return route login public guard shared
syn keyword doomConditional if else match
syn keyword doomRepeat while for in
syn keyword doomBoolean true false none some
syn keyword doomType Int Bool Str Id Html Json Answer List Map Option Request Response
syn match doomBuiltin /\<\%(db\|fs\|net\|http\|json\|id\|password\|secret\|random\|time\|text\|list\)\.\h\w*/
syn match doomContract /^\s*\zs\%(requires\|ensures\)\ze\s\+[^ =]/
syn match doomResult /\%(\<ensures\s.*\)\@<=\<result\>/
syn match doomFunction /\<\h\w*\ze(/
syn match doomNumber /\<\d\+\>/
syn match doomHole /{\h\w*}/ contained
syn match doomEscape /\\[nt"\\]\|{{\|}}/ contained
syn region doomString start=/"/ skip=/\\./ end=/"/ oneline contains=doomEscape,doomHole
syn match doomComment /\/\/.*$/ contains=@Spell
hi def link doomKeyword Keyword
hi def link doomConditional Conditional
hi def link doomRepeat Repeat
hi def link doomBoolean Boolean
hi def link doomType Type
hi def link doomBuiltin Special
hi def link doomContract Keyword
hi def link doomResult Special
hi def link doomFunction Function
hi def link doomNumber Number
hi def link doomHole Identifier
hi def link doomEscape SpecialChar
hi def link doomString String
hi def link doomComment Comment
let b:current_syntax = 'doom'
