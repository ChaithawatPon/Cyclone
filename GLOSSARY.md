# Cyclone

A macOS menu-bar utility. While you drag a file in Finder, holding Shift opens a wheel under the cursor. Dropping the file on a slice converts it to that format.

## Language

**Wheel**:
The borderless radial menu that appears under the cursor during a Shift-drag. It is made of slices.
_Avoid_: Menu, popup, overlay

**Slice**:
One wedge of the Wheel, standing for one target format.
_Avoid_: Wedge, button, item

**Source file**:
The file being dragged. Its type decides which slices the Wheel offers, and its own format does not appear as a slice.
_Avoid_: Input, original (when a file name is meant)

**Convert**:
Turn a Source file into another format. The result is a new file next to the Source file; the Source file is never changed.
_Avoid_: Transform, export

**Shift-drag**:
Holding Shift while dragging a Source file in Finder. It is the only way to open the Wheel.
_Avoid_: Summon, trigger

**Image**:
A Source file that is a picture. PNG and JPEG convert to other formats; HEIC, WebP, TIFF, GIF and BMP can only be merged.

**Document**:
A Source file in DOCX, XLSX or PPTX. Its only slice is PDF. A PDF is a Source file too: its slices are TXT, DOCX, JPEG and PNG, and PPTX when LibreOffice is installed.
_Avoid_: Office file

**Single PDF**:
The PDF slice when two or more pictures are dragged: one PDF per picture. With one file the same slice reads `PDF`.
_Avoid_: Separate PDFs, single page PDF

**Page ring**:
The outer circles that open while the cursor rests on Merge PDF or an image's PDF slice. It offers the Page sizes.
_Avoid_: Sub-wheel, second wheel, outer slices

**Page size**:
The paper a picture is put on: Original (the picture's own shape), A4, A5 or A6. It is not a Slice: a Slice picks what to make, a Page size only picks its paper.
_Avoid_: Format, paper slice

**Merge PDF**:
The slice offered when two or more Source files are all images. It writes one PDF, one page per picture, in file-name order (not drag order: Finder does not keep click order; numbers compare as numbers), named after the first picture in that order (`name-merged.pdf`). Not a file type.
_Avoid_: Combine, join, PDF merge

**Cutout**:
The slice on a PNG or JPEG that removes the background. It is not a file type: it writes `name cutout.png`, a PNG with a transparent background, next to the Source file. Hidden on macOS 13.
_Avoid_: Remove background (in code), mask

**Page folder**:
The folder a PDF with more than one page becomes when converted to JPEG or PNG. It sits next to the Source file, is named after it, and holds one picture per page (`page-01.jpg`, `page-02.jpg`...). A one-page PDF gives a single picture file instead.
_Avoid_: Output folder, album

**Optional tool**:
A program the user installs with brew (LibreOffice, ffmpeg, pandoc). Cyclone only detects it. A Slice that needs a missing Optional tool is hidden.
_Avoid_: Plugin, dependency

**AirDrop slice**:
The last Slice on the Wheel, offered for every drag. Dropping on it sends all dragged files by AirDrop instead of converting them. It is not a file type, and it is never cut to fit the Wheel.
_Avoid_: Share button, send slice
