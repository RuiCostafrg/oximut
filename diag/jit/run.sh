#!/bin/bash
set -u
cd "$(dirname "$0")"
cc -O2 -Wall -o query query.c && ./query
