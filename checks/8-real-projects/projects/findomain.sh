# A subdomain finder; the names it found are stored in SQLite and compared by later runs
REPO=Findomain/Findomain
COMMIT=d4b0ad4d48897a6713906cc7a9699177215c03f9
APT="libssl-dev pkg-config"
# The other tests open no database.
FILTER='test(/^database::/) or (binary(cli) and test(/sqlite|storing_the_same|database/))'
