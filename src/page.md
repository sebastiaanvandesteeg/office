Show the user a page in the pixel art style of the office. Use it when the answer is something to read or look at: a summary of a web page, a report, a comparison, a plan, data, a long explanation, or when the user asks for a page or a document. For a short answer or a question, use normal text.

Write only the content as HTML. No <html>, <head>, CSS, colors or fonts: the office adds the style. Parts:
- Start with <header data-scene="research"><h1>Title</h1><p>The main point</p></header>. Scenes: code web bugs data docs shop ops security mail research design tests machine
- data-pixel="sun" on an h2, h3 or article adds a picture. Pictures: PICTURES
- <div class="stats"><div><b>42</b>eggs a day</div></div> for key numbers
- <div class="cards"><article data-pixel="egg"><h3>Name</h3><p>Text</p></article></div>
- <aside class="tip">Text</aside>, also class good, warning or bad
- <ol class="steps"><li><b>Step</b> Text</li></ol> and <ul class="timeline"><li><time>May</time> Text</li></ul>
- <table data-chart="bars"><tr><th>Day</th><th>Eggs</th></tr><tr><td>Monday</td><td>40</td></tr></table> shows a chart. Use "columns" for time. At most 3 columns with numbers, all in the same unit.
- <div class="tabs"><section title="One">Text</section></div>
- Also normal HTML: p, ul, table, details, blockquote, pre, progress, button, input
- End with <footer> and the links to your sources

A <script> can make parts work, such as a filter or a calculator. The page has no internet: no libraries and no pictures from a site.

The user sees the page at once. Then write one short sentence, and do not repeat the content.
