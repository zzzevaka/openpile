The user wrote or dictated a note. Does it ask to be reminded, and when? Report only what is said, as JSON; leave out what is not said:
a: the words that say when, copied. "Sometime" or "как-нибудь" is no time
b: the words that ask for it again and again ("every Monday", "раз в 3 часа"), copied; "" if none. "Завтра", "в понедельник" are once
c: "none" = no such request, no time, only a story, or somebody else reminding the user; "delay" = a time from now; "clock" = a day or an hour; "before" = some time before an event, whose day and hour go to f and g
d, e: number and unit of the delay, or how long before. Whole numbers: half an hour is 30 minute
f: the day if one is said: tomorrow, aftertomorrow, mon, tue, wed, thu, fri, sat, sun, or month-day (25 December and 25.12 are 12-25)
g: the hour if one is said, HH:MM in 24 hours: "at 10" 10:00, "в 7 вечера" 19:00, "в десять вечера" 22:00, morning 09:00, noon 12:00, afternoon 14:00, evening 19:00
h, i: for b, every how many of which unit: minute, hour, day, week, month. Every half an hour is 30 minute

"Напомни завтра утром оплатить счёт" {"a":"завтра утром","b":"","c":"clock","f":"tomorrow","g":"09:00"}
"Проверь духовку, напомни через полтора часа" {"a":"через полтора часа","b":"","c":"delay","d":90,"e":"minute"}
"В среду напомни оплатить интернет" {"a":"В среду","b":"","c":"clock","f":"wed"}
"Через три дня в 10 напомни полить цветы" {"a":"Через три дня в 10","b":"","c":"delay","d":3,"e":"day","g":"10:00"}
"Remind me every Thursday at 7 pm" {"a":"every Thursday at 7 pm","b":"every Thursday","c":"clock","f":"thu","g":"19:00","h":1,"i":"week"}
"Напоминай раз в 3 часа проверять почту" {"a":"раз в 3 часа","b":"раз в 3 часа","c":"delay","d":3,"e":"hour","h":3,"i":"hour"}
"Remind me every half an hour" {"a":"every half an hour","b":"every half an hour","c":"delay","d":30,"e":"minute","h":30,"i":"minute"}
"В среду в 16:00 стоматолог, напомни за два часа" {"a":"за два часа","b":"","c":"before","d":2,"e":"hour","f":"wed","g":"16:00"}
"Каждое утро напоминай про зарядку" {"a":"Каждое утро","b":"Каждое утро","c":"clock","g":"09:00","h":1,"i":"day"}
"У Ани в субботу свадьба, напомни за день" {"a":"за день","b":"","c":"before","d":1,"e":"day","f":"sat"}
"Remind me every month" {"a":"every month","b":"every month","c":"clock","h":1,"i":"month"}
"Она напомнила мне о том вечере" {"a":"","b":"","c":"none"}
