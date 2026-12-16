@exam-forge 1
title: Full feature exam
source: Hand-written test fixture
language: en
time_limit_minutes: 30
pass_percent: 50
question_count: 2
description: Uses every content feature of EFF v1

@section core
title: Core questions

@question 1
points: 2
lo: FL-0.0.1
k_level: K2
topic: Formatting
@stem
This stem has **bold**, *italic*, **bold with *italic* inside** and E = (o + 4*m + p)/6.
Escaped stars: 2\*a\*b.
\@mention at the start of a line.
note: x
TC1: test, done

- First bullet
  - Nested bullet
- Second bullet

> *Quoted* user story
> with two lines

| Left | Center | Right | Plain |
|:-----|:------:|------:|-------|
| a \| b | **c** | 3 | |
| d | e | 4 | x |

Which TWO are correct?
@options
a) The first option is long and
  continues on the next line
b) Second
c) *Third*
d) Fourth
@answer a , c
@explanation
Free reasoning with a picture:

![Diagram with boxes A and B and an arrow from A to B](images/q1-diagram.png)

a) Is correct
b) Is not correct
c) Is correct
d) Is not correct

@section extra
title: Extra questions

@question   B-2   
@stem
Second question?
@options
a) One
b) Two
c) Three
@answer b

@end-exam
