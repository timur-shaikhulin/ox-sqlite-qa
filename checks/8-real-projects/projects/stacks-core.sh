# The Stacks blockchain node; its burn chain, block headers, Merkle trie index, contract state, mempool and signer databases are in SQLite
REPO=stacks-network/stacks-core
COMMIT=582c1c238f4106f90655e173b3b8835839d212e9
TOOLCHAIN=1.98.0
ARGS=(-p stacks-marf -p stackslib -p stacks-signer --lib)
# The databases' own modules. The whole suite takes the project's CI 16
# machines: left out for time are the simulated networks (net, chainstate::tests,
# the coordinator of Nakamoto) and the costs and large runs of contracts.
FILTER='package(stacks-marf)
  or (package(stacks-signer) and test(/^signerdb/))
  or (package(stackslib) and test(/^(burnchains|chainstate::burn|chainstate::coordinator|chainstate::stacks::db|core|cost_estimates|util_lib)::/))
  or (package(stackslib) and test(/^chainstate::nakamoto::(tests|signer_set)::/))
  or (package(stackslib) and test(/^clarity_vm::(clarity|special|tests::(ast|smoke|epoch_switch|events|forking|ephemeral))::/))
  or (package(stackslib) and test(/^net::(db|atlas|stackerdb::tests::db)::/))'
TIMEOUT=300
OLD_API=1
