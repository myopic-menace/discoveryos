#!/bin/bash
# A person's home folder with ordinary things in it.
set -e
H="$1"; mkdir -p "$H"/{Documents/House,Documents/Recipes,Downloads,Pictures,.config/discovery,Documents/Vault/.obsidian}; cd "$H"
echo '{"folders":["Documents","Downloads"],"edit":true,"editable":["Documents","Downloads"]}' > .config/discovery/ai.json
mkdir -p .config/obsidian; echo "{\"vaults\":{\"a1\":{\"path\":\"$H/Documents/Vault\",\"ts\":1}}}" > .config/obsidian/obsidian.json
cat > /tmp/lease.txt <<'X'
RESIDENTIAL LEASE AGREEMENT

This lease is between Harbor Point Rentals LLC (Landlord) and J. Walker (Tenant) for 418 Alder Street, Unit 3.

1. TERM. The lease begins on March 1, 2026 and ends on February 28, 2027. Tenant must give 60 days' written notice before moving out.

2. RENT. Rent is $1,475 per month, due on the 1st. A late fee of $75 applies after the 5th.

3. DEPOSIT. A security deposit of $1,475 is held and returned within 30 days of move-out.

4. PETS. Up to two cats are allowed with a one-time fee of $200. No dogs.
X
(cd /tmp && soffice --headless --convert-to pdf lease.txt >/dev/null 2>&1 && soffice --headless --convert-to docx lease.txt >/dev/null 2>&1)
cp /tmp/lease.pdf Documents/House/lease.pdf
printf 'DENVER WATER\nBill date December 3, 2026\nAmount due $61.20\nDue by December 28, 2026\n' > /tmp/bill.txt; (cd /tmp && soffice --headless --convert-to pdf bill.txt >/dev/null 2>&1); cp /tmp/bill.pdf Downloads/scan0001.pdf
convert -size 900x500 xc:white -font DejaVu-Sans -pointsize 34 -fill black -annotate +40+80 'CORNER CAFE\n\n2 x Latte        9.00\n1 x Bagel        4.25\nTax              1.06\nTOTAL           14.31\nThank you!' /tmp/receipt.png; cp /tmp/receipt.png Pictures/
python3 - "$H" <<'X'
import random,sys,csv
random.seed(3); r=["Date,Description,Category,Amount"]
for m in (10,11,12):
    for d in range(1,28,3):
        c,n=random.choice([("Groceries","Safeway"),("Groceries","Costco"),("Gas","Shell"),("Eating out","Taco Bus"),("Bills","Xcel Energy")])
        r.append(f"2026-{m}-{d:02d},{n},{c},{random.uniform(8,160):.2f}")
p=sys.argv[1]+"/Documents/spending.csv"; open(p,"w").write("\n".join(r)+"\n")
s={}
for x in csv.DictReader(open(p)): s[(x["Date"][:7],x["Category"])]=s.get((x["Date"][:7],x["Category"]),0)+float(x["Amount"])
print("TRUTH spending", {f"{a} {b}":round(v,2) for (a,b),v in s.items()})
X
printf "Grandma's chili\n\n2 lb ground beef, 2 cans kidney beans, 1 onion, 3 tbsp chili powder, 1 can tomatoes. Simmer 2 hours. Serves 8.\n" > "Documents/Recipes/chili.txt"
printf '# Garden\nPlanted garlic on October 12. Tomatoes got blight, try Defiant next year. #garden\nSee [[Tools]]\n' > Documents/Vault/Garden.md; echo "Sharpen the hoe. [[Garden]]" > Documents/Vault/Tools.md
