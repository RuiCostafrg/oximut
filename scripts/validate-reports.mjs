#!/usr/bin/env node
import { readFile, readdir, stat } from 'node:fs/promises';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import Ajv2020 from 'ajv/dist/2020.js';

const schema = JSON.parse(await readFile(new URL('../docs/report.schema.json', import.meta.url), 'utf8'));
const ajv = new Ajv2020({ allErrors: true });
const validate = ajv.compile(schema);

const FAMILIES = ['arithmetic', 'array-declaration', 'arrow-function', 'assignment-operator', 'block-statement', 'boolean-literal', 'comparison-boundary', 'conditional-expression', 'equality-operator', 'logical-operator', 'method-expression', 'object-literal', 'optional-chaining', 'regex', 'string-literal', 'unary-operator', 'update-operator'];

// Cross-field rules the JSON schema cannot express. Consumers such as ts-crap
// reject reports that break them, so CI checks every emitted report too.
function checkBindings(report) {
  const outcomeFields = {
    killed: 'killed', survived: 'survived', 'no-coverage': 'noCoverage',
    invalid: 'invalid', timeout: 'timeout',
    'infrastructure-error': 'infrastructureError',
    'resource-exhausted': 'resourceExhausted', skipped: 'skipped',
  };
  const counts = Object.fromEntries(Object.values(outcomeFields).map(field => [field, 0]));
  for (const mutant of report.mutants) counts[outcomeFields[mutant.outcome]]++;
  for (const [field, count] of Object.entries({ total: report.mutants.length, ...counts })) {
    if (report.summary[field] !== count) {
      throw new Error(`summary.${field} says ${report.summary[field]}; mutant records show ${count}`);
    }
  }

  const detected = counts.killed + counts.timeout;
  const denominator = detected + counts.survived + counts.noCoverage;
  const score = denominator === 0 ? null : 100 * detected / denominator;
  const summary = report.summary;
  // Early schema-v1 reports omit detected, but still include denominator and score.
  if (Object.hasOwn(summary, 'detected') && summary.detected !== detected) {
    throw new Error('summary.detected says ' + summary.detected + '; mutant records show ' + detected);
  }
  if (summary.scoreDenominator !== denominator) {
    throw new Error('summary.scoreDenominator says ' + summary.scoreDenominator + '; mutant records show ' + denominator);
  }
  // Allow floating-point roundoff, not rounding to a display percentage.
  if (score === null ? summary.score !== null : summary.score === null || Math.abs(summary.score - score) > 1e-12) {
    throw new Error('summary.score says ' + summary.score + '; mutant records imply ' + score);
  }
  // A mutant that could not be scored makes a run incomplete. The CLI also marks a run
  // incomplete for a failed baseline or cleanup, so only a claim of completeness is checked.
  const unscored = counts.invalid + counts.infrastructureError + counts.resourceExhausted + counts.skipped;
  if (summary.complete && unscored) {
    throw new Error('summary.complete says true; ' + unscored + ' mutant(s) could not be scored');
  }

  if (report.sources) {
    const counts = new Map();
    for (const source of report.sources) {
      if (counts.has(source.file)) throw new Error(`sources lists ${source.file} twice`);
      counts.set(source.file, 0);
    }
    for (const mutant of report.mutants) {
      if (!counts.has(mutant.file)) throw new Error(`mutant ${mutant.id} is in ${mutant.file}, which sources does not list`);
      counts.set(mutant.file, counts.get(mutant.file) + 1);
    }
    for (const source of report.sources) {
      if (counts.get(source.file) !== source.mutants) {
        throw new Error(`sources says ${source.file} has ${source.mutants} mutant(s); the report has ${counts.get(source.file)}`);
      }
    }
  }
  if (report.mutators) {
    const { selection, families } = report.mutators;
    if (new Set(families).size !== families.length) throw new Error('mutators.families repeats a family');
    if (selection === 'all' && families.length !== FAMILIES.length) throw new Error('mutators.selection is "all" but families is not every family');
    if (selection === 'subset' && !families.length) throw new Error('mutators.selection is "subset" but families is empty');
    const unselected = report.mutants.find(mutant => !families.includes(mutant.operator));
    if (unselected) throw new Error(`mutant ${unselected.id} uses ${unselected.operator}, which mutators.families does not list`);
  }
}

export function validateReport(report, label = 'report') {
  if (!validate(report)) throw new Error(`${label}: ${ajv.errorsText(validate.errors, { separator: '; ' })}`);
  try { checkBindings(report); }
  catch (error) { throw new Error(`${label}: ${error.message}`); }
}

// Explicit files are always validated, regardless of their names or contents.
// Directories recursively select report.json and *-report.json only.
async function collect(input) {
  const info = await stat(input);
  if (info.isFile()) return [input];
  if (!info.isDirectory()) throw new Error(`${input}: expected a file or directory`);
  const paths = [];
  for (const entry of await readdir(input, { withFileTypes: true })) {
    const path = join(input, entry.name);
    if (entry.isDirectory()) paths.push(...await collect(path));
    else if (entry.isFile() && /^(?:report|.+-report)\.json$/.test(entry.name)) paths.push(path);
  }
  return paths;
}

export async function validateReports(inputs) {
  if (!inputs.length) throw new Error('Provide one or more report files or directories');
  let count = 0;
  for (const input of inputs) {
    const files = await collect(resolve(input));
    if (!files.length) throw new Error(`${input}: no matching report files`);
    for (const file of files.sort()) {
      let report;
      try { report = JSON.parse(await readFile(file, 'utf8')); }
      catch (error) { throw new Error(`${file}: cannot read JSON: ${error.message}`); }
      validateReport(report, file);
      count++;
    }
  }
  return count;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    const count = await validateReports(process.argv.slice(2));
    console.log(`Validated ${count} report(s) against docs/report.schema.json`);
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
