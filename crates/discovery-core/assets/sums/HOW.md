Call save_file with a name ending in .html and only this as its content, with its own title, boxes and sum. Its look, and keeping what was entered, are put around it:
<title>Fuel cost</title>
<form>
<label>Miles <input name="miles" type="number" value="120"></label>
<details><summary>More details</summary>
<label>Miles per gallon <input name="mpg" type="number" value="30"></label>
<label>Price per gallon <input name="price" type="number" value="3.50"></label>
</details>
</form>
<script>
function work(v) {
  const gallons = v.miles / v.mpg;
  return ['$' + (gallons * v.price).toFixed(2), gallons.toFixed(1) + ' gallons'];
}
</script>
work(v) runs at every change. v has each box by its name: a number, true or false for a checkbox, the chosen value of a select. The first thing it gives back stands large at the top, at most three others as a small line each under it, short like “352 sq ft of wall”. At most 5 boxes stand before “More details”, each with its usual value in it. A label is a name and its unit, never an instruction. No style, button, heading or explanation. The result is never written into the form: work(v) gives it back.
