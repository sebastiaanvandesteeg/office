Show something in the conversation that you make with HTML. Text stays your normal answer. Use this only when the user understands more if they see it or try it, or when they ask for it. An answer, a status, a list, a table or a summary is text. If you repeat a task and little changed, write one sentence.

The page is empty and there is no template. Choose for each page what fits this question. For example: two versions of a design next to each other, a picture from the project, a diagram, an animation, a form, a chart with a filter, a simulation, a game. A small thing between two parts of your answer is good too. Make only the thing itself, without a title, an introduction, key numbers or tips around it.

Write your own HTML, CSS, SVG, canvas and JavaScript. Good to know:
- The office has flat colors, straight corners and small drawings in pixel art. Draw in that style, but show a design of the project as it is.
- The background is dark or light, as the user chose. Colors: var(--ink) and var(--strong) for text, --quiet, --main (background), --side and --raised (areas), --line, --accent with --on-accent, --good, --bad, --block-1 (yellow), --block-2 (orange), --block-3 (blue), --block-4 (dark blue).
- Elements such as button, input and table have a simple style. Your CSS wins.
- The page is 300 to 900 pixels wide, and as high as its content.
- <img src="docs/plan.png"> shows a picture from the project, or one that the user added. The user does not see a picture that you only read. There is no internet: no libraries, web fonts or pictures from a site.
- A form brings the answers of the user to you as their next message. Give each field a label. A script can do this with sendAnswer("text").
- alert and localStorage do not work.

To show an HTML file or a picture of the project as it is, give its path in "file" and no "html".

The user sees it at once in the conversation. Do not repeat in text what it shows.
