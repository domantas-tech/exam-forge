@exam-forge 1
title: ISTQB CTFL v4.0 — Sample Exam A (excerpt)
source: ISTQB CTFL v4.0 Sample Exam A, Questions + Answers v1.7 (2025-04-01). © International Software Testing Qualifications Board. Extract for non-commercial use.
language: en
time_limit_minutes: 60
pass_percent: 65
question_count: 6
description: Six questions from the official sample exam showing every EFF feature

@section main
title: Sample exam

@question 5
points: 1
lo: FL-1.4.2
k_level: K2
@stem
Which of the following factors have a SIGNIFICANT influence on the test approach?

i. The SDLC
ii. The number of defects detected in previous projects
iii. The identified product risks
iv. New regulatory requirements forcing formal white-box testing
v. The test environment setup
@options
a) i, ii have significant influence
b) i, iii, iv have significant influence
c) ii, iv, v have significant influence
d) iii, v have significant influence
@answer b
@explanation
i. Is true. The SDLC has an influence on the test approach
ii. Is false. The number of defects detected in previous projects may have some influence, but this is not as significant as i, iii and iv
iii. Is true. The identified product risks are one of the most important factors influencing the test approach
iv. Is true. Regulatory requirements are important factors influencing the test approach
v. Is false. The test environment has no significant influence on the test approach

Thus:
a) Is not correct
b) Is correct
c) Is not correct
d) Is not correct

@question 6
points: 1
lo: FL-1.4.5
k_level: K2
@stem
Which TWO of the following tasks belong MAINLY to a testing role?
@options
a) Configure test environments
b) Maintain the product backlog
c) Design solutions to new requirements
d) Create the test plan
e) Analyze the test basis
@answer a, e
@explanation
a) Is correct. This is done by the testers
b) Is not correct. The product backlog is built and maintained by the product owner
c) Is not correct. This is done by the development team
d) Is not correct. This is a managerial role
e) Is correct. This is done by the testers since its technical task done as part of a test analysis.

@question 14
points: 1
lo: FL-2.2.3
k_level: K2
@stem
You are testing a user story with three acceptance criteria: AC1, AC2 and AC3. AC1 is covered by test case TC1, AC2 by TC2, and AC3 by TC3. The test execution history had three test runs on three consecutive versions of the software as follows:

|         | Execution 1 | Execution 2 | Execution 3 |
|---------|-------------|-------------|-------------|
| **TC1** | (1) Failed  | (4) Passed  | (7) Passed  |
| **TC2** | (2) Passed  | (5) Failed  | (8) Passed  |
| **TC3** | (3) Failed  | (6) Failed  | (9) Passed  |

Tests are repeated once you are informed that all defects found in the test run are corrected and a new version of the software is available.
Which of the above tests are executed as regression tests?
@options
a) Only 4, 7, 8, 9
b) Only 5, 7
c) Only 4, 6, 8, 9
d) Only 5, 6
@answer b

@question 23
points: 1
lo: FL-4.2.4
k_level: K3
@stem
You test a system whose lifecycle is modeled by the state transition diagram shown below. The system starts in the INIT state and ends its operation in the OFF state.

![State transition diagram. States: INIT, DEBUG MODE, IN OPERATION, ON HOLD, OFF. Transitions: INIT --test--> DEBUG MODE; INIT --run--> IN OPERATION; IN OPERATION --error--> DEBUG MODE; DEBUG MODE --done--> OFF; IN OPERATION --pause--> ON HOLD; ON HOLD --resume--> IN OPERATION; ON HOLD --done--> OFF.](images/q23-state-diagram.png)

What is the MINIMAL number of test cases to achieve valid transitions coverage?
@options
a) 4
b) 2
c) 7
d) 3
@answer d
@explanation
"test" and "error" transitions cannot occur in one test case.
Neither can both "done" transitions.
This means we need at least three test cases to achieve transition coverage. For example:
TC1: test, done
TC2: run, error, done
TC3: run, pause, resume, pause, done

Thus:
a) Is not correct
b) Is not correct
c) Is not correct
d) Is correct

@question 29
points: 1
lo: FL-4.5.3
k_level: K3
@stem
Consider the following user story:

> *As an Editor*
> *I want to review content before it is published*
> *so that I can ensure the grammar is correct*

and its acceptance criteria:

- The user can log in to the content management system with "Editor" role
- The editor can view existing content pages
- The editor can edit the page content
- The editor can add markup comments
- The editor can save changes
- The editor can reassign to the "content owner" role to make updates

Which of the following is the BEST example of an ATDD test for this user story?
@options
a) Test if the editor can save the document after edit the page content
b) Test if the content owner can log in and make updates to the content
c) Test if the editor can schedule the edited content for publication
d) Test if the editor can reassign to another editor to make updates
@answer a
@explanation
a) Is correct. This test covers two acceptance criteria: one about editing the document and one about saving changes
b) Is not correct. Acceptance criteria cover the editor activities, not the content owner activities
c) Is not correct. Scheduling the edited content for publication may be a nice feature, but it is not covered by the acceptance criteria
d) Is not correct. Acceptance criteria state about reassigning from an editor to the content owner, not to another editor

@section additional
title: Additional questions

@question A1
points: 1
lo: FL-1.1.2
k_level: K2
@stem
You were given a task to analyze and fix causes of failures in a new system to be released.

Which activity are you performing?
@options
a) Debugging
b) Software testing
c) Requirement elicitation
d) Defect management
@answer a
@explanation
a) Is correct. Debugging is the process of finding, analyzing, and removing the causes of failures in a component or system
b) Is not correct. Testing is the process concerned with planning, preparation and evaluation of a component or system and related work products to determine that they satisfy specified requirements, to demonstrate that they are fit for purpose and to detect defects. It is not related to fixing causes of failures
c) Is not correct. Requirement elicitation is the process of gathering, capturing, and consolidating requirements from available sources. It is not related to fixing causes of failures
d) Is not correct. Defect management is the process of recognizing, recording, classifying, investigating, resolving, and disposing of defects. It is not related to fixing causes of failures

@end-exam
