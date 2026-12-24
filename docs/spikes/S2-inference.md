# S2: Where can the model run while another app is in front?

Question: which of the four options in PLAN.md section 4.2 gives an acceptable time per step?

**The phone test answers** (`docs/PHONE-TEST.md`, Q4, Q5, Q7, Q13, Q14, Q16, Q19, Q27, Q28, Q31), with the model that is installed or else with a fixed load:

| Option | What runs | What the test says |
|---|---|---|
| A | llama.cpp on the processor, Jarvis behind the other app | Tokens per second with 1, 2 and 4 threads, in front and behind; how iOS limits it; whether the engine's own rests keep it under that; what ten minutes of heat leave of it |
| B | Apple's own model | Whether it is there, how fast, and after how many requests iOS refuses behind another app |
| C | The model on the graphics chip, Jarvis in front for each step | The time to the front and back. The model itself does not run there yet |
| D | The model inside the runner | Not tested. A crash or full memory would take the runner along, and Apple's documents say no to the graphics chip behind another app |

Nothing is left to do by hand but this: install another model (Control > On-device model) and run the test again. Compare the two reports; the reader says what a step costs.

What needs other builds, not other phone settings, is measured on Arm machines first: LiteRT-LM (`tools/engine-bench`), KleidiAI, weights copied for the i8mm instructions instead of mapped for Accelerate, pictures as input.

Pass (PLAN.md S2): at least one option under about 10 seconds per text step. If none is: a smaller model, a shorter prompt, option C for long prompts, or the provider decision (PLAN.md 4.4).
