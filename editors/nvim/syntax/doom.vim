if exists('b:current_syntax') | finish | endif
syn keyword doomKeyword module import needs fn pub struct let return route login public guard shared upload live migrate
syn match doomKeyword /\%(^\s*\%(login\|route\)\>.*\)\@<=\<\%(accounts\|second_factor\|required\|mail\|open\|fresh\)\>\ze\%(.*=>\)\@=/
syn keyword doomConditional if else match
syn keyword doomRepeat while for in
syn match doomRepeat /\<\%(break\|continue\)\>\ze\s*\%([;}]\|\/\/\|$\)/
syn keyword doomBoolean true false none some
syn keyword doomType Int Bool Str Id Html Json Answer Upload Time List Map Option Request Response
syn match doomKeyword /\<enum\ze\s\+\u\|\<const\ze\s\+\h\w*\s*=/
syn match doomKeyword /^\s*\zstools\ze\s\+"\|^\s*\zstool\ze\s\+\h\w*\s\+\%(public\|guard\)\>/
syn match doomKeyword /\<\%(json\|reads\|aside\)\ze\s*\%(json\s*\)\?=>/
syn match doomBuiltin /\<\%(db\|fs\|net\|http\|json\|id\|password\|secret\|random\|time\|text\|list\|upload\|mail\|account\|personal\)\.\h\w*/
syn match doomContract /^\s*\zs\%(requires\|ensures\|invariant\|decreases\|keeps\|check\)\ze\s\+[^ =]/
syn match doomContract /\<\%(all\|any\)\ze\s\+\h\w*\s\+in\>/
syn match doomJob /^\s*\zs\%(every\|daily\)\ze\s\+"/
syn match doomResult /\%(\<ensures\s.*\)\@<=\<result\>/
syn match doomResult /\%(\<invariant\s.*\)\@<=\<done\>/
syn match doomFunction /\<\h\w*\ze(/
syn match doomNumber /\<\d\+\>/
syn match doomHole /{\h\w*\%(\.\h\w*\)*}/ contained
syn match doomEscape /\\[nt"\\]\|{{\|}}/ contained
syn region doomString start=/"/ skip=/\\./ end=/"/ oneline contains=doomEscape,doomHole
syn region doomString start=/"""\ze\s*$/ skip=/\\./ end=/^\s*\zs"""/ contains=doomEscape,doomHole
syn match doomComment /\/\/.*$/ contains=@Spell
hi def link doomKeyword Keyword
hi def link doomJob Keyword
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
